// Original, actual ARM64 NDK NativeActivity. No Lua, Java class or network.
#include <android/native_activity.h>
#include <android/asset_manager.h>
#include <android/configuration.h>
#include <android/native_window.h>
#include <android/input.h>
#include <android/looper.h>
#include <android/keycodes.h>
#include <android/log.h>
#include <sys/eventfd.h>
#include <sys/epoll.h>
#include <unistd.h>
#include <pthread.h>
#include <GLES2/gl2.h>
#ifdef SIGNAL_GUEST_EGL
#include <EGL/egl.h>
#endif
#include <cstdint>
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace {
struct Garden {
    unsigned int visit;
    unsigned int frames;
    int width,height;
    int phase;
    bool focused,saved,window;
    AInputQueue* queue;
    ALooper* looper;
    int selected,selection_before;
    unsigned int taps,keys,motions;
    int held_dpad;
    unsigned int resumes,pauses,gains,losses,canceled_keys;
    int64_t pointer_down_time;
    bool pointer_down;
    unsigned char rgb[18];
    char save_path[512], selection_path[512];
#ifdef SIGNAL_GUEST_EGL
    EGLDisplay display;
    EGLContext context;
    EGLSurface surface;
    unsigned int restored_frames;
#endif
};
[[noreturn]] void bad(const char* message) {
    __android_log_print(ANDROID_LOG_ERROR,"signalgarden","error: %s",message);
    std::abort();
}
Garden& get(ANativeActivity* a) {
    if(!a || !a->instance) bad("missing native state");
    return *static_cast<Garden*>(a->instance);
}
void start(ANativeActivity* a) {
    auto& s=get(a);if(s.phase!=0)bad("start order");s.phase=1;
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","start visit=%u",s.visit);
}
void resume(ANativeActivity* a) {
    auto& s=get(a);
    if(s.phase!=1 && (s.phase!=3 || !s.window || !s.queue || s.focused))bad("resume order");
    s.phase=2;++s.resumes;
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","resume frames=%u selected=%d",s.frames,s.selected);
}
// A guest eventfd can be writable, readable, both, or temporarily full.
// A related epoll fd is readable until the guest itself consumes its event.
void check_looper_descriptors(ALooper* looper) {
    int marker=41;
    const int ev=eventfd(0,EFD_CLOEXEC|EFD_NONBLOCK);
    const int ep=epoll_create1(EPOLL_CLOEXEC);
    if(ev<0||ep<0)bad("event multiplexer create");
    auto observe=[&](int id,int file,int bits) {
        int fd=123,flags=123;void* tag=&fd;
        if(ALooper_pollOnce(0,&fd,&flags,&tag)!=id || fd!=file || flags!=bits ||
            tag!=(id==ALOOPER_POLL_TIMEOUT?nullptr:&marker))
            bad("looper descriptor readiness or identity");
    };
    constexpr int in=ALOOPER_EVENT_INPUT,out=ALOOPER_EVENT_OUTPUT;
    if(ALooper_addFd(looper,ev,81,in|out,nullptr,&marker)!=1)bad("looper combined eventfd registration");
    observe(81,ev,out);
    if(eventfd_write(ev,1)!=0)bad("write event marker");
    observe(81,ev,in|out);
    // Fill to UINT64_MAX-1, at which point another unit cannot be written.
    if(eventfd_write(ev,UINT64_MAX-2)!=0)bad("fill actual event counter");
    observe(81,ev,in);
    eventfd_t count=0;
    if(eventfd_read(ev,&count)!=0||count!=UINT64_MAX-1)bad("drain actual event counter");
    observe(81,ev,out);
    if(ALooper_removeFd(looper,ev)!=1)bad("remove counter watch");
    epoll_event item{};item.events=EPOLLIN|EPOLLONESHOT;item.data.u64=0x7341;
    if(epoll_ctl(ep,EPOLL_CTL_ADD,ev,&item)!=0 ||
       ALooper_addFd(looper,ep,82,in,nullptr,&marker)!=1)bad("looper epoll registration");
    observe(ALOOPER_POLL_TIMEOUT,0,0);
    if(eventfd_write(ev,7)!=0)bad("signal actual nested source");
    observe(82,ep,in);observe(82,ep,in);
    epoll_event got{};
    if(epoll_wait(ep,&got,1,0)!=1||got.data.u64!=item.data.u64||got.events!=EPOLLIN)
        bad("guest epoll payload or oneshot");
    observe(ALOOPER_POLL_TIMEOUT,0,0);
    if(eventfd_read(ev,&count)!=0||count!=7)bad("epoll observation consumed data");
    if(close(ep)!=0||close(ev)!=0)bad("descriptor close");
    observe(ALOOPER_POLL_TIMEOUT,0,0);
    int pipes[2];if(pipe(pipes)!=0)bad("create guest pipe");
    // Windows synchronous anonymous pipes do not expose byte capacity. A
    // normal refusal is honest; the Linux package separately requires support.
    if(ALooper_addFd(looper,pipes[1],83,out,nullptr,&marker)==1) {
        observe(83,pipes[1],out);
        if(ALooper_removeFd(looper,pipes[1])!=1)bad("remove writer");
        __android_log_print(ANDROID_LOG_INFO,"signalgarden","looper observed real pipe write capacity");
    }
    if(ALooper_addFd(looper,pipes[0],84,in,nullptr,&marker)!=1||close(pipes[1])!=0)
        bad("watch pipe peer close");
    observe(84,pipes[0],ALOOPER_EVENT_HANGUP);
    if(close(pipes[0])!=0)bad("close pipe reader");
    observe(ALOOPER_POLL_TIMEOUT,0,0);
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","looper eventfd empty/partial/full/drained, epoll one-shot, pipe hangup passed");
}
struct CallbackTrial { ALooper* looper; int fd, tid, phase; };
static void expect_fd_callback_return() {
    int fd=739, events=749; void* marker=&fd;
    if(ALooper_pollOnce(0,&fd,&events,&marker)!=ALOOPER_POLL_CALLBACK || fd || events || marker)
        bad("native callback poll result or stale outputs");
}
static int after_replacement(int fd,int mask,void* data) {
    auto& trial=*static_cast<CallbackTrial*>(data);
    eventfd_t count=0;
    if(fd!=trial.fd || mask!=ALOOPER_EVENT_INPUT || gettid()!=trial.tid ||
       ALooper_forThread()!=trial.looper || (trial.phase!=2 && trial.phase!=3) ||
       eventfd_read(fd,&count)!=0 || count!=(trial.phase==2?7u:11u))
        bad("replacement fd callback arguments or byte ownership");
    return ++trial.phase==3 ? 1:0;
}
static int before_replacement(int fd,int mask,void* data) {
    auto& trial=*static_cast<CallbackTrial*>(data);
    eventfd_t count=0;
    if(fd!=trial.fd || mask!=ALOOPER_EVENT_INPUT || gettid()!=trial.tid ||
       ALooper_forThread()!=trial.looper || (trial.phase!=0 && trial.phase!=1) ||
       eventfd_read(fd,&count)!=0 || count!=(trial.phase==0?3u:5u))
        bad("original fd callback arguments or thread");
    if(++trial.phase==1) return 1;
    if(ALooper_addFd(trial.looper,fd,ALOOPER_POLL_CALLBACK,ALOOPER_EVENT_INPUT,
        after_replacement,&trial)!=1 || eventfd_write(fd,7)!=0)bad("replace fd callback");
    expect_fd_callback_return();
    if(trial.phase!=3)bad("nested poll did not return through real replacement callback");
    return 0; // Drop this invocation, never the new registration on the same fd.
}
void check_looper_callbacks(ALooper* looper) {
    CallbackTrial trial={looper,eventfd(0,EFD_CLOEXEC|EFD_NONBLOCK),gettid(),0};
    if(trial.fd<0 || ALooper_addFd(looper,trial.fd,ALOOPER_POLL_CALLBACK,ALOOPER_EVENT_INPUT,
        before_replacement,&trial)!=1) bad("register actual fd callback");
    for(int marker: {3,5,11}) {
        if(eventfd_write(trial.fd,static_cast<eventfd_t>(marker))!=0)bad("signal callback event");
        expect_fd_callback_return();
    }
    if(trial.phase!=4 || eventfd_write(trial.fd,13)!=0 ||
        ALooper_pollOnce(0,nullptr,nullptr,nullptr)!=ALOOPER_POLL_TIMEOUT ||
        ALooper_removeFd(looper,trial.fd)!=0)bad("zero return did not retire current registration");
    eventfd_t count=0;
    if(eventfd_read(trial.fd,&count)!=0||count!=13||close(trial.fd)!=0)bad("callback consumed a post-retirement event");
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","real fd callbacks=4 nested=1 same-thread=1 replacement-preserved=1 retired=1");
}
// The Android NDK allows addFd/removeFd from any thread. Registration must
// not transfer callback execution, a caller's looper, or an fd's data.
struct CrossLooper {
    ALooper* target;
    int fd, owner_tid, helper_tid;
    unsigned received;
};
static int on_cross_thread_signal(int fd,int events,void* opaque) {
    auto& q=*static_cast<CrossLooper*>(opaque);
    eventfd_t payload=0;
    if(gettid()!=q.owner_tid || ALooper_forThread()!=q.target || fd!=q.fd ||
       events!=ALOOPER_EVENT_INPUT || eventfd_read(fd,&payload) || payload!=19)
        bad("cross-thread callback ran on wrong looper or changed payload");
    ++q.received;
    return 0;
}
static void* register_from_worker(void* opaque) {
    auto& q=*static_cast<CrossLooper*>(opaque);
    q.helper_tid=gettid();
    ALooper* mine=ALooper_prepare(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS);
    if(q.owner_tid==q.helper_tid || !mine || mine==q.target || ALooper_forThread()!=mine)
        bad("expected separate registering worker and looper");
    // Keep an independent registration on this thread for the same fd. The
    // other looper's add/remove must never steal this local registration.
    if(ALooper_addFd(mine,q.fd,91,ALOOPER_EVENT_INPUT,nullptr,&q)!=1)
        bad("helper local registration");
    if(ALooper_addFd(q.target,q.fd,92,ALOOPER_EVENT_INPUT,nullptr,&q)!=1)
        bad("cross-thread fd registration refused");
    if(ALooper_removeFd(q.target,q.fd)!=1 || ALooper_removeFd(q.target,q.fd)!=0 ||
       ALooper_removeFd(mine,q.fd)!=1 || ALooper_forThread()!=mine)
        bad("cross-thread removal hit the wrong registration");
    if(ALooper_addFd(q.target,q.fd,ALOOPER_POLL_CALLBACK,ALOOPER_EVENT_INPUT,
        on_cross_thread_signal,&q)!=1 || eventfd_write(q.fd,19)!=0)
        bad("cross-thread fd callback registration or signal");
    return nullptr;
}
static void check_cross_thread_looper(ALooper* target) {
    CrossLooper q={target,eventfd(0,EFD_CLOEXEC|EFD_NONBLOCK),gettid(),0,0};
    if(q.fd<0) bad("cross-thread event counter unavailable");
    ALooper_acquire(target); // target stays alive across the explicitly joined worker
    pthread_t helper;
    if(pthread_create(&helper,nullptr,register_from_worker,&q)!=0 ||
       pthread_join(helper,nullptr)!=0)bad("registering guest worker did not join");
    expect_fd_callback_return();
    if(!q.helper_tid || q.received!=1 || ALooper_removeFd(target,q.fd)!=0 ||
       ALooper_pollOnce(0,nullptr,nullptr,nullptr)!=ALOOPER_POLL_TIMEOUT || close(q.fd))
        bad("cross-thread event was lost or delivered twice");
    ALooper_release(target);
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","cross-thread fd add/remove reached target; separate registrations=2 callbacks-on-owner=1 workers-joined=1");
}
constexpr int kInputIdent=77;
void queue_created(ANativeActivity* a,AInputQueue* queue) {
    auto& s=get(a);
    if(s.phase!=2 || !queue || s.queue)bad("input queue create order");
    s.looper=ALooper_prepare(ALOOPER_PREPARE_ALLOW_NON_CALLBACKS);
    if(!s.looper || ALooper_forThread()!=s.looper)bad("owner looper unavailable");
    // Wake/timeout carry no input source. A client reusing the poll slots must
    // not dispatch the previous frame's source a second time.
    int fd=23, events=ALOOPER_EVENT_INPUT;
    void* source=&s;
    ALooper_wake(s.looper);
    if(ALooper_pollOnce(0,&fd,&events,&source)!=ALOOPER_POLL_WAKE || fd || events || source)
        bad("wake retained stale native poll outputs");
    fd=37;events=ALOOPER_EVENT_OUTPUT;source=&s;
    if(ALooper_pollOnce(0,&fd,&events,&source)!=ALOOPER_POLL_TIMEOUT || fd || events || source)
        bad("timeout retained stale native poll outputs");
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","looper wake and timeout returned clean outputs");
    check_looper_descriptors(s.looper);
    check_looper_callbacks(s.looper);
    check_cross_thread_looper(s.looper);
    ALooper_acquire(s.looper);
    s.queue=queue;
    AInputQueue_attachLooper(queue,s.looper,kInputIdent,nullptr,&s);
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","input queue attached");
}
int choose(const Garden& s,float x) {
    const int block=s.width/11;
    const float center0=static_cast<float>(s.width/2-3*block);
    return std::clamp(static_cast<int>(std::lround((x-center0)/block)),0,6);
}
void input(Garden& s) {
    if(!s.queue || !s.looper)bad("redraw without input queue");
    int events=0;
    void* data=nullptr;
    const int ident=ALooper_pollOnce(0,nullptr,&events,&data);
    if(ident==ALOOPER_POLL_TIMEOUT || ident==ALOOPER_POLL_WAKE)return;
    if(ident!=kInputIdent || data!=&s || !(events&ALOOPER_EVENT_INPUT))
        bad("actual input queue poll contract");
    for(unsigned i=0;i<64 && AInputQueue_hasEvents(s.queue)>0;++i) {
        AInputEvent* event=nullptr;
        if(AInputQueue_getEvent(s.queue,&event)<0 || !event)bad("queued event unavailable");
        if(AInputQueue_preDispatchEvent(s.queue,event))continue;
        int handled=0;
        switch(AInputEvent_getType(event)) {
        case AINPUT_EVENT_TYPE_MOTION: {
            if(AMotionEvent_getPointerCount(event)!=1 || AMotionEvent_getPointerId(event,0)!=0)
                bad("single pointer ownership mismatch");
            const int action=AMotionEvent_getAction(event)&AMOTION_EVENT_ACTION_MASK;
            const int64_t down=AMotionEvent_getDownTime(event),time=AMotionEvent_getEventTime(event);
            const float x=AMotionEvent_getX(event,0),y=AMotionEvent_getY(event,0);
            if(time<down || !std::isfinite(x) || !std::isfinite(y) ||
               AMotionEvent_getRawX(event,0)!=x || AMotionEvent_getRawY(event,0)!=y)
                bad("pointer metadata mismatch");
            const auto history=AMotionEvent_getHistorySize(event);
            if (history>16 || (action!=AMOTION_EVENT_ACTION_MOVE && history) ||
                AMotionEvent_getAxisValue(event,AMOTION_EVENT_AXIS_X,0)!=x ||
                AMotionEvent_getAxisValue(event,AMOTION_EVENT_AXIS_Y,0)!=y)
                bad("motion history/axes ownership mismatch");
            int64_t prev=down;
            for(size_t i=0;i<history;++i) {
                const int64_t at=AMotionEvent_getHistoricalEventTime(event,i);
                const float hx=AMotionEvent_getHistoricalX(event,0,i),hy=AMotionEvent_getHistoricalY(event,0,i);
                if(at<prev || at>time || !std::isfinite(hx) || !std::isfinite(hy) ||
                    AMotionEvent_getHistoricalRawX(event,0,i)!=hx || AMotionEvent_getHistoricalRawY(event,0,i)!=hy ||
                    AMotionEvent_getHistoricalAxisValue(event,AMOTION_EVENT_AXIS_X,0,i)!=hx ||
                    AMotionEvent_getHistoricalAxisValue(event,AMOTION_EVENT_AXIS_Y,0,i)!=hy)
                    bad("invalid past motion sample");
                __android_log_print(ANDROID_LOG_INFO,"signalgarden","move history i=%u n=%u x=%d y=%d",
                    static_cast<unsigned>(i),static_cast<unsigned>(history),static_cast<int>(hx),static_cast<int>(hy));
                prev=at;
            }
            ++s.motions;
            switch(action) {
            case AMOTION_EVENT_ACTION_DOWN:
                if(s.pointer_down)bad("duplicate pointer down");
                s.pointer_down=true;s.pointer_down_time=down;s.selection_before=s.selected;
                s.selected=choose(s,x);handled=1;
                break;
            case AMOTION_EVENT_ACTION_MOVE:
            case AMOTION_EVENT_ACTION_UP:
            case AMOTION_EVENT_ACTION_CANCEL:
                if(!s.pointer_down || down!=s.pointer_down_time)bad("pointer sequence mismatch");
                if(action==AMOTION_EVENT_ACTION_CANCEL)s.selected=s.selection_before;
                else s.selected=choose(s,x);
                if(action==AMOTION_EVENT_ACTION_UP)++s.taps;
                if(action!=AMOTION_EVENT_ACTION_MOVE)s.pointer_down=false;
                handled=1;
                break;
            default: bad("unexpected motion action");
            }
            __android_log_print(ANDROID_LOG_INFO,"signalgarden",
                "motion action=%d x=%d y=%d selected=%d taps=%u",action,
                static_cast<int>(x),static_cast<int>(y),s.selected,s.taps);
            break;
        }
        case AINPUT_EVENT_TYPE_KEY: {
            const int action=AKeyEvent_getAction(event),key=AKeyEvent_getKeyCode(event);
            if(AKeyEvent_getEventTime(event)<AKeyEvent_getDownTime(event))bad("key timestamp mismatch");
            if(key==AKEYCODE_DPAD_LEFT || key==AKEYCODE_DPAD_RIGHT) {
                if(action==AKEY_EVENT_ACTION_DOWN && AKeyEvent_getRepeatCount(event)==0)
                    s.held_dpad=key;
                if(action==AKEY_EVENT_ACTION_UP && s.held_dpad==key) {
                    s.held_dpad=0;
                    if(AKeyEvent_getFlags(event)&AKEY_EVENT_FLAG_CANCELED)++s.canceled_keys;
                    else {
                        s.selected=std::clamp(s.selected<0?3:s.selected+(key==AKEYCODE_DPAD_LEFT?-1:1),0,6);
                        ++s.keys;
                    }
                }
                handled=1;
            }
            __android_log_print(ANDROID_LOG_INFO,"signalgarden","key action=%d code=%d flags=%d selected=%d keys=%u",action,key,AKeyEvent_getFlags(event),s.selected,s.keys);
            break;
        }
        default: break;
        }
        AInputQueue_finishEvent(s.queue,event,handled);
    }
}
void queue_destroyed(ANativeActivity* a,AInputQueue* queue) {
    auto& s=get(a);
    if(s.phase!=3 || !queue || queue!=s.queue || !s.looper)bad("input queue destroy order");
    AInputQueue_detachLooper(queue);
    ALooper_release(s.looper);
    s.queue=nullptr;s.looper=nullptr;s.pointer_down=false;
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","input queue detached motions=%u taps=%u keys=%u",s.motions,s.taps,s.keys);
}
#ifdef SIGNAL_GUEST_EGL
struct SavedGarden { uint32_t magic; int32_t selected; uint32_t frames,check; };
constexpr uint32_t kSavedMagic=0x53474547u;
uint32_t saved_check(const SavedGarden& v){
    return kSavedMagic^static_cast<uint32_t>(v.selected)^v.frames^0x39d4b512u;
}
void* save_instance(ANativeActivity* a,size_t* size){
    auto& s=get(a);
    if(!size||!s.frames||!s.window||s.phase!=2)bad("owner EGL save phase");
    auto* saved=static_cast<SavedGarden*>(std::malloc(sizeof(SavedGarden)));
    if(!saved)bad("owner EGL save allocation");
    *saved=SavedGarden{kSavedMagic,s.selected,s.frames,0};saved->check=saved_check(*saved);
    *size=sizeof(SavedGarden);
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","owner EGL instance save bytes=%zu frames=%u selected=%d check=%08x",*size,s.frames,s.selected,saved->check);
    return saved;
}
void open_owner_egl(Garden& s,ANativeWindow* w){
    s.display=eglGetDisplay(EGL_DEFAULT_DISPLAY);
    if(s.display==EGL_NO_DISPLAY)bad("owner EGL display");
    EGLint n=-7;
    // New owner-managed profiles require genuine logical initialization.
    const bool not_initialized=!eglGetConfigs(s.display,nullptr,0,&n)&&n==-7&&eglGetError()==EGL_NOT_INITIALIZED;
    (void)eglGetError();
    EGLint major=0,minor=0;
    if(!eglInitialize(s.display,&major,&minor))bad("owner EGL initialize");
    const EGLint attrs[]={EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_SURFACE_TYPE,EGL_WINDOW_BIT,
        EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_NONE};
    EGLConfig old=nullptr,cfg=nullptr;
    if(!eglChooseConfig(s.display,attrs,&old,1,&n)||n!=1||!old)bad("owner EGL config");
    if(!eglTerminate(s.display))bad("owner EGL initial logical terminate");
    n=-8;
    const bool expired=!eglGetConfigs(s.display,nullptr,0,&n)&&n==-8&&eglGetError()==EGL_NOT_INITIALIZED;
    (void)eglGetError();
    if(!eglInitialize(s.display,&major,&minor)||!eglChooseConfig(s.display,attrs,&cfg,1,&n)||n!=1||!cfg)
        bad("owner EGL reinitialize");
    EGLint canary=813;
    const bool fresh=cfg!=old&&!eglGetConfigAttrib(s.display,old,EGL_RED_SIZE,&canary)&&canary==813&&eglGetError()==EGL_BAD_CONFIG;
    (void)eglGetError();
    const EGLint requested[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    s.context=eglCreateContext(s.display,cfg,EGL_NO_CONTEXT,requested);
    s.surface=eglCreateWindowSurface(s.display,cfg,w,nullptr);
    if(s.context==EGL_NO_CONTEXT||s.surface==EGL_NO_SURFACE||
       !eglMakeCurrent(s.display,s.surface,s.surface,s.context))bad("actual owner EGL make-current refused");
    EGLint width=0,height=0,version=0;
    if(!eglQuerySurface(s.display,s.surface,EGL_WIDTH,&width)||
       !eglQuerySurface(s.display,s.surface,EGL_HEIGHT,&height)||width!=s.width||height!=s.height||
       !eglQueryContext(s.display,s.context,EGL_CONTEXT_CLIENT_VERSION,&version)||version!=2||
       eglGetCurrentContext()!=s.context||eglGetCurrentSurface(EGL_DRAW)!=s.surface)
        bad("owner EGL actual drawable/context identity");
    // This compatibility display is private to the host and admits
    // termination only after every guest-owned drawable has retired.
    if(eglTerminate(s.display)||eglGetError()!=EGL_BAD_ACCESS||eglGetCurrentContext()!=s.context)
        bad("live owner EGL object termination did not refuse");
    if(!not_initialized||!expired||!fresh)bad("owner EGL logical display generation mismatch");
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","owner EGL current %dx%d version=%d logical-init=pass config-generation=pass",width,height,version);
}
void close_owner_egl(Garden& s){
    if(!eglMakeCurrent(s.display,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT))
        bad("owner EGL unbind failed");
    // Unlike a query on a live framebuffer, an explicitly released Android
    // thread must not write a made-up attachment value or touch other contexts.
    GLint untouched=19753;
    glBindFramebuffer(GL_FRAMEBUFFER,991);
    glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER,GL_DEPTH_ATTACHMENT,GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME,&untouched);
    if(untouched!=19753)bad("unbound framebuffer query overwrote caller output");
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","owner EGL unbound framebuffer output unchanged");
    if(!eglDestroySurface(s.display,s.surface)||!eglDestroyContext(s.display,s.context)||
       !eglReleaseThread()||!eglTerminate(s.display))bad("owner EGL actual retirement");
    EGLint n=-11;
    if(eglGetCurrentContext()!=EGL_NO_CONTEXT||eglGetCurrentSurface(EGL_DRAW)!=EGL_NO_SURFACE||
       eglGetCurrentDisplay()!=EGL_NO_DISPLAY||eglGetConfigs(s.display,nullptr,0,&n)||n!=-11||
       eglGetError()!=EGL_NOT_INITIALIZED)bad("owner EGL logical display not retired");
    s.context=EGL_NO_CONTEXT;s.surface=EGL_NO_SURFACE;s.display=EGL_NO_DISPLAY;
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","owner EGL retired frames=%u logical-terminate=pass",s.frames);
}
#endif
void window_created(ANativeActivity* a,ANativeWindow* w) {
    auto& s=get(a);if(s.phase!=2||!w||s.window)bad("window creation order");
    s.width=ANativeWindow_getWidth(w);s.height=ANativeWindow_getHeight(w);
    if(s.width<100||s.height<100)bad("unexpected window dimensions");
    // Check two public framework paths against this Activity's actual window.
    AConfiguration* config=AConfiguration_new();
    if(!config)bad("window configuration allocation");
    AConfiguration_fromAssetManager(config,a->assetManager);
    const auto expected=s.width>s.height ? ACONFIGURATION_ORIENTATION_LAND : ACONFIGURATION_ORIENTATION_PORT;
    const auto native_orientation=AConfiguration_getOrientation(config);
    AConfiguration_delete(config);
    if(native_orientation!=expected)bad("NDK configuration orientation disagrees with native window");
    auto* env=a->env;
    auto context=env->FindClass("android/content/Context");
    auto res_class=env->FindClass("android/content/res/Resources");
    auto config_class=env->FindClass("android/content/res/Configuration");
    if(!context||!res_class||!config_class||env->ExceptionCheck())bad("orientation framework classes");
    auto res_get=env->GetMethodID(context,"getResources","()Landroid/content/res/Resources;");
    auto cfg_get=env->GetMethodID(res_class,"getConfiguration","()Landroid/content/res/Configuration;");
    auto field=env->GetFieldID(config_class,"orientation","I");
    if(!res_get||!cfg_get||!field||env->ExceptionCheck())bad("orientation framework members");
    auto res=env->CallObjectMethod(a->clazz,res_get);
    if(!res||env->ExceptionCheck())bad("window resources");
    auto cfg=env->CallObjectMethod(res,cfg_get);
    if(!cfg||env->ExceptionCheck()||!env->IsInstanceOf(cfg,config_class))bad("window Configuration object");
    auto java_orientation=env->GetIntField(cfg,field);
    if(env->ExceptionCheck()||java_orientation!=native_orientation)bad("Java Configuration orientation disagrees with native window");
    auto metrics_class=env->FindClass("android/util/DisplayMetrics");
    auto metrics_get=env->GetMethodID(res_class,"getDisplayMetrics","()Landroid/util/DisplayMetrics;");
    if(!metrics_class||!metrics_get||env->ExceptionCheck())bad("display metric members");
    auto metrics=env->CallObjectMethod(res,metrics_get);
    if(!metrics||env->ExceptionCheck()||!env->IsInstanceOf(metrics,metrics_class))bad("display metrics object");
    auto wf=env->GetFieldID(metrics_class,"widthPixels","I");
    auto hf=env->GetFieldID(metrics_class,"heightPixels","I");
    if(!wf||!hf||env->ExceptionCheck())bad("display metrics fields");
    if(env->GetIntField(metrics,wf)!=s.width||env->GetIntField(metrics,hf)!=s.height||env->ExceptionCheck())
        bad("Java display metrics disagree with native window");
    env->DeleteLocalRef(metrics);env->DeleteLocalRef(metrics_class);
    env->DeleteLocalRef(cfg);env->DeleteLocalRef(res);env->DeleteLocalRef(config_class);
    env->DeleteLocalRef(res_class);env->DeleteLocalRef(context);
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","Configuration.orientation Java=%d NDK=%d actual-window=%dx%d",java_orientation,native_orientation,s.width,s.height);
    s.window=true;
#ifdef SIGNAL_GUEST_EGL
    open_owner_egl(s,w);
#endif
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","window=%dx%d",s.width,s.height);
}
void window_resized(ANativeActivity* a,ANativeWindow* w) {
    auto& s=get(a);if(!s.window||!w)bad("window resize order");
    s.width=ANativeWindow_getWidth(w);s.height=ANativeWindow_getHeight(w);
    if(s.width<100||s.height<100)bad("unexpected resize dimensions");
}
void rect(ANativeActivity* a,const ARect* bounds) {
    const auto& s=get(a);
    if(!bounds||bounds->left!=0||bounds->top!=0||bounds->right!=s.width||bounds->bottom!=s.height)
        bad("content rectangle mismatch");
}
void focus(ANativeActivity* a,int f) {
    auto& s=get(a);
    if(s.phase!=2 || s.focused==(f!=0))bad("focus order");
    s.focused=f!=0;
    if(s.focused)++s.gains;
    else {
        ++s.losses;s.held_dpad=0;
        if(s.pointer_down){s.selected=s.selection_before;s.pointer_down=false;}
    }
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","focus=%d frames=%u selected=%d",f,s.frames,s.selected);
}
void paint(Garden& s,int x,int y,int w,int h,int color) {
    if(w<=0||h<=0)return;
    const auto* p=s.rgb+color*3;
    glScissor(x,y,w,h);
    glClearColor(p[0]/255.0f,p[1]/255.0f,p[2]/255.0f,1);
    glClear(GL_COLOR_BUFFER_BIT);
}
void redraw(ANativeActivity* a,ANativeWindow* w) {
    auto& s=get(a);if(s.phase!=2||!s.window||!s.focused||!w)bad("redraw order");
    input(s);
    ++s.frames;
    glViewport(0,0,s.width,s.height);
    glDisable(GL_SCISSOR_TEST);
    glClearColor(s.rgb[0]/255.f,s.rgb[1]/255.f,s.rgb[2]/255.f,1);
    glClear(GL_COLOR_BUFFER_BIT);
    glEnable(GL_SCISSOR_TEST);
    // The visible garden: a dark background, seven independently evolving
    // stems, contrasting tips and a small persistent-visit indicator.
    const int block=s.width/11, margin=s.height/10, maxh=s.height-3*margin;
    paint(s,s.width/2-4*block,margin/2,8*block,margin/3,1);
    for(int i=0;i<7;++i){
        const unsigned int tick=(s.frames+17u*static_cast<unsigned int>(i))%90u;
        const unsigned int wave=tick<45u?tick:90u-tick;
        const int height=maxh/5+static_cast<int>(wave)*maxh/60;
        const int x=s.width/2-3*block+i*block-block/3;
        paint(s,x,margin,2*block/3,height,2+(i%3));
        paint(s,x,margin+height,2*block/3,margin/4,5);
        if(s.selected==i)paint(s,x,margin/2+margin/3,2*block/3,margin/5,5);
    }
    for(unsigned int i=0;i<(s.visit%8u);++i)
        paint(s,s.width/8+static_cast<int>(i)*block/3,s.height-margin,block/5,margin/4,5);
#ifdef SIGNAL_GUEST_EGL
    if(s.restored_frames)paint(s, s.width*4/5,s.height-margin,block/2,margin/2,2);
#endif
    glDisable(GL_SCISSOR_TEST);
    if(glGetError()!=GL_NO_ERROR)bad("actual GLES draw failed");
#ifdef SIGNAL_GUEST_EGL
    if(!eglSwapBuffers(s.display,s.surface))bad("owner EGL driver swap");
#endif
}
void pause(ANativeActivity* a) {
    auto& s=get(a);if(s.phase!=2||s.focused)bad("pause order");s.phase=3;++s.pauses;
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","pause frames=%u selected=%d",s.frames,s.selected);
}
void window_destroyed(ANativeActivity* a,ANativeWindow* w) {
    auto& s=get(a);if(!w||!s.window||s.phase!=3)bad("window destroy order");
#ifdef SIGNAL_GUEST_EGL
    close_owner_egl(s);
#endif
    s.window=false;
}
void stop(ANativeActivity* a) {
    auto& s=get(a);
    if(s.phase!=3||s.window||!s.frames||s.resumes!=s.pauses||s.gains!=s.losses)bad("stop order");
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","lifecycle resumes=%u pauses=%u gains=%u losses=%u canceled_keys=%u",
                        s.resumes,s.pauses,s.gains,s.losses,s.canceled_keys);
    auto* out=std::fopen(s.save_path,"wb");
    if(!out)bad("private state create failed");
    const bool written=std::fwrite(&s.visit,sizeof s.visit,1,out)==1;
    const bool closed=std::fclose(out)==0;
    if(!written||!closed)bad("private state write failed");
    auto* selection=std::fopen(s.selection_path,"wb");
    if(!selection)bad("selection state create failed");
    const bool selection_written=std::fwrite(&s.selected,sizeof s.selected,1,selection)==1;
    const bool selection_closed=std::fclose(selection)==0;
    if(!selection_written||!selection_closed)bad("selection state write failed");
    s.saved=true;s.phase=4;
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","stop visit=%u frames=%u saved=1 selected=%d taps=%u keys=%u",s.visit,s.frames,s.selected,s.taps,s.keys);
}
void destroy(ANativeActivity* a) {
    auto& s=get(a);if(s.phase!=4||!s.saved)bad("destroy order");
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","destroy visit=%u frames=%u",s.visit,s.frames);
    std::free(a->instance);a->instance=nullptr;
}
void resource_title(ANativeActivity* a) {
#ifdef SIGNAL_TITLE_ID
    JNIEnv* env=a->env;
    jclass cls=env->FindClass("android/content/Context");
    jclass res=env->FindClass("android/content/res/Resources");
    if(!cls||!res||env->ExceptionCheck())bad("resource class unavailable");
    auto get_resources=env->GetMethodID(cls,"getResources","()Landroid/content/res/Resources;");
    auto get_string=env->GetMethodID(res,"getString","(I)Ljava/lang/String;");
    if(!get_resources||!get_string||env->ExceptionCheck())bad("resource methods unavailable");
    auto resources=env->CallObjectMethod(a->clazz,get_resources);
    if(!resources||env->ExceptionCheck())bad("resources unavailable");
    AConfiguration* config=AConfiguration_new();
    if(!config)bad("resource configuration allocation");
    AConfiguration_fromAssetManager(config,a->assetManager);
    char lang[4]={'!',0,0,'?'},country[4]={'!',0,0,'?'};
    AConfiguration_getLanguage(config,lang+1);AConfiguration_getCountry(config,country+1);
    if(lang[0]!='!'||lang[3]!='?'||country[0]!='!'||country[3]!='?')
        bad("configuration locale width");
    const bool french=lang[1]=='f'&&lang[2]=='r';
    const bool canada=french&&country[1]=='C'&&country[2]=='A';
    const char* expected_title=canada?"Jardin des signaux CA":french?"Jardin des signaux":"Signal Garden ";
    const auto read_text=[&](jint id,const char* expected,bool prefix) {
        jvalue arg{};arg.i=id;
        auto text=static_cast<jstring>(env->CallObjectMethodA(resources,get_string,&arg));
        if(!text||env->ExceptionCheck())bad("resource title mismatch");
        const char* decoded=env->GetStringUTFChars(text,nullptr);
        if(!decoded||(prefix?std::strncmp(decoded,expected,std::strlen(expected))!=0:
            std::strcmp(decoded,expected)!=0))bad("resource bytes mismatch");
        if(prefix&&env->GetStringLength(text)!=16)bad("neutral title UTF16 width");
        __android_log_print(ANDROID_LOG_INFO,"signalgarden","package resource id=%x text=%s",id,decoded);
        env->ReleaseStringUTFChars(text,decoded);env->DeleteLocalRef(text);
    };
    read_text(SIGNAL_TITLE_ID,expected_title,!french);
    read_text(SIGNAL_REFERENCE_ID,expected_title,!french);
    const jmethodID get_integer=env->GetMethodID(res,"getInteger","(I)I");
    const jmethodID get_boolean=env->GetMethodID(res,"getBoolean","(I)Z");
    if(!get_integer||!get_boolean||env->ExceptionCheck())bad("typed resources unavailable");
    jvalue scalar{};scalar.i=SIGNAL_STRENGTH_ID;
    const jint strength=env->CallIntMethodA(resources,get_integer,&scalar);
    scalar.i=SIGNAL_ENABLED_ID;
    const jboolean enabled=env->CallBooleanMethodA(resources,get_boolean,&scalar);
    if(env->ExceptionCheck()||strength!=(french?29:17)||enabled!=(french?JNI_TRUE:JNI_FALSE))
        bad("typed locale resources mismatch");
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","locale integer=%d bool=%d",strength,enabled);
    const auto orientation=AConfiguration_getOrientation(config);
    const bool wide=orientation==ACONFIGURATION_ORIENTATION_LAND;
    if(!wide&&orientation!=ACONFIGURATION_ORIENTATION_PORT)bad("missing orientation for resource lookup");
    const char* layout=canada?"Jardin CA":french?(wide?"Jardin horizontal":"Jardin sans orientation"):
        (wide?"Landscape garden":"Portrait garden");
    read_text(SIGNAL_LAYOUT_ID,layout,false);
    read_text(SIGNAL_LAYOUT_ALIAS_ID,layout,false);
    scalar.i=SIGNAL_COLUMNS_ID;
    const auto columns=env->CallIntMethodA(resources,get_integer,&scalar);
    scalar.i=SIGNAL_WIDE_ID;
    const auto wide_flag=env->CallBooleanMethodA(resources,get_boolean,&scalar);
    if(env->ExceptionCheck()||columns!=(wide?4:2)||wide_flag!=(wide?JNI_TRUE:JNI_FALSE))
        bad("resource layout typed values disagreed with display");
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","layout-resource=%s columns=%d wide=%d",layout,columns,wide_flag);
    read_text(SIGNAL_CAPTION_ID,french?"Signal local":"Local signal",false);
    read_text(SIGNAL_NEUTRAL_ID,"Neutral root",false);
    if(french)read_text(SIGNAL_LOCAL_ONLY_ID,"Seulement en français",false);
    else {
        jvalue arg{};arg.i=SIGNAL_LOCAL_ONLY_ID;
        auto missing=env->CallObjectMethodA(resources,get_string,&arg);
        jthrowable error=env->ExceptionOccurred();env->ExceptionClear();
        auto not_found=env->FindClass("android/content/res/Resources$NotFoundException");
        if(missing||!error||!not_found||!env->IsInstanceOf(error,not_found))
            bad("nonmatching localized-only resource");
        env->DeleteLocalRef(error);env->DeleteLocalRef(not_found);
    }
    __android_log_print(ANDROID_LOG_INFO,"signalgarden",
        "locale=%02x%02x-%02x%02x table-selection=pass title=%s",
        static_cast<unsigned char>(lang[1]),static_cast<unsigned char>(lang[2]),
        static_cast<unsigned char>(country[1]),static_cast<unsigned char>(country[2]),expected_title);
    AConfiguration_delete(config);
    env->DeleteLocalRef(resources);env->DeleteLocalRef(res);env->DeleteLocalRef(cls);
#else
    (void)a;
#endif
}
} // namespace

extern "C" __attribute__((visibility("default"))) void ANativeActivity_onCreate(
    ANativeActivity* a, void* saved, size_t size) {
    if(!a||!a->callbacks||!a->vm||!a->env||!a->clazz||!a->assetManager||!a->internalDataPath)
        bad("native activity ABI mismatch");
#ifdef SIGNAL_GUEST_EGL
    if((saved&&size!=sizeof(SavedGarden))||(!saved&&size))bad("owner EGL saved-instance extent");
#else
    if(saved||size)bad("unexpected native instance state");
#endif
    auto* s=static_cast<Garden*>(std::calloc(1,sizeof(Garden)));
    if(!s)bad("native allocation unavailable");
    a->instance=s;s->selected=-1;
    const int n=std::snprintf(s->save_path,sizeof s->save_path,"%s/launch-count.bin",a->internalDataPath);
    if(n<=0||static_cast<std::size_t>(n)>=sizeof s->save_path)bad("private path invalid");
    if(auto* in=std::fopen(s->save_path,"rb")){
        if(std::fread(&s->visit,sizeof s->visit,1,in)!=1||std::fclose(in)!=0)bad("private state invalid");
    }
    ++s->visit;
    auto* palette=AAssetManager_open(a->assetManager,"palette.bin",AASSET_MODE_STREAMING);
    unsigned char extra=0;
    if(!palette||AAsset_read(palette,s->rgb,sizeof s->rgb)!=sizeof s->rgb||AAsset_read(palette,&extra,1)!=0)
        bad("mounted palette unavailable");
    AAsset_close(palette);
    resource_title(a);
    const int selection_len=std::snprintf(s->selection_path,sizeof s->selection_path,"%s/selected-stem.bin",a->internalDataPath);
    if(selection_len<0||static_cast<size_t>(selection_len)>=sizeof s->selection_path)bad("selection path unavailable");
    if(auto* saved_selection=std::fopen(s->selection_path,"rb")) {
        const bool read=std::fread(&s->selected,sizeof s->selected,1,saved_selection)==1;
        const bool closed=std::fclose(saved_selection)==0;
        if(!read||!closed||s->selected< -1||s->selected>6)bad("selection state invalid");
    }
#ifdef SIGNAL_GUEST_EGL
    if(saved){
        SavedGarden v{};std::memcpy(&v,saved,sizeof(v));
        if(v.magic!=kSavedMagic||!v.frames||v.selected< -1||v.selected>6||v.check!=saved_check(v))
            bad("owner EGL instance state corrupt");
        s->restored_frames=v.frames;s->selected=v.selected;
        __android_log_print(ANDROID_LOG_INFO,"signalgarden","owner EGL instance restored bytes=%zu frames=%u selected=%d check=%08x",size,v.frames,v.selected,v.check);
    }
    a->callbacks->onSaveInstanceState=save_instance;
#endif
    a->callbacks->onInputQueueCreated=queue_created;
    a->callbacks->onInputQueueDestroyed=queue_destroyed;
    a->callbacks->onStart=start;
    a->callbacks->onResume=resume;
    a->callbacks->onNativeWindowCreated=window_created;
    a->callbacks->onNativeWindowResized=window_resized;
    a->callbacks->onContentRectChanged=rect;
    a->callbacks->onWindowFocusChanged=focus;
    a->callbacks->onNativeWindowRedrawNeeded=redraw;
    a->callbacks->onPause=pause;
    a->callbacks->onNativeWindowDestroyed=window_destroyed;
    a->callbacks->onStop=stop;
    a->callbacks->onDestroy=destroy;
    __android_log_print(ANDROID_LOG_INFO,"signalgarden","onCreate visit=%u selected=%d",s->visit,s->selected);
}
