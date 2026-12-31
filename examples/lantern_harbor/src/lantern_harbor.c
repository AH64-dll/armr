// Original worker-thread game. Android owns ANativeActivity_onCreate and
// the lifecycle command pipe: its installed NDK native_app_glue implements
// those. This file only provides a real android_main and app callbacks.
#include <android_native_app_glue.h>
#include <android/input.h>
#include <android/configuration.h>
#include <android/keycodes.h>
#include <android/log.h>
#include <android/native_window.h>
#include <android/native_activity.h>
#include <EGL/egl.h>
#include <GLES2/gl2.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <sys/eventfd.h>
#include <sys/epoll.h>
#include <sys/timerfd.h>
#include <sys/syscall.h>
#include <stddef.h>
#include <time.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef struct {
    EGLDisplay display;
    EGLContext context;
    EGLSurface surface;
    int width,height;
    int selected,before_drag;
    bool focused,resumed,drag,finish_requested;
    int held_dpad;
    unsigned resumes,pauses,focus_gains,focus_losses,canceled_keys;
    unsigned instance_marker,animation_seed;
    unsigned int frames,visits,taps,keys,motions,starts,stops,windows,terms;
    char save[512];
} Harbor;

// Guest-owned, versioned Activity state. The private disk file deliberately
// excludes this activity-local marker and animation phase. A normal process
// reopen will NOT restore them; official saved-instance recreation can.
typedef struct {
    uint32_t magic,version,lane,marker,frames,check;
} SavedHarbor;
_Static_assert(sizeof(SavedHarbor)==24,"saved-instance ABI byte size");
static uint32_t state_check(const SavedHarbor* s) {
    return s->magic ^ s->version ^ s->lane ^ s->marker ^ s->frames ^ UINT32_C(0xc85a13e7);
}
static const uint32_t kSavedMagic=UINT32_C(0x48415242); // HARB

static void log_failure(const char* reason) {
    __android_log_print(ANDROID_LOG_ERROR,"lanternharbor","failure: %s",reason);
    abort();
}
static int clamp_lane(int n) { return n<0?0:n>4?4:n; }
static int lane(const Harbor* h,float x) {
    if(h->width<=0)return h->selected;
    return clamp_lane((int)(x*5.0f/h->width));
}
static void load_save(struct android_app* app,Harbor* h) {
    const int n=snprintf(h->save,sizeof(h->save),"%s/lantern_state.bin",app->activity->internalDataPath);
    if(n<=0 || (size_t)n>=sizeof(h->save))log_failure("private path name too long");
    uint32_t data[2]={0,2};
    FILE* in=fopen(h->save,"rb");
    if(in) {
        if(fread(data,sizeof(data),1,in)!=1 || data[1]>4)log_failure("private state invalid");
        if(fclose(in)!=0)log_failure("private state read close");
    }
    h->visits=data[0]+1;h->selected=(int)data[1];
}
static void save(Harbor* h) {
    const uint32_t data[]={h->visits,(uint32_t)h->selected};
    FILE* out=fopen(h->save,"wb");
    if(!out)log_failure("private state open");
    const bool ok=fwrite(data,sizeof(data),1,out)==1;
    if(fclose(out)!=0 || !ok)log_failure("private state save");
}
static void save_instance(struct android_app* app,const Harbor* h) {
    // Native app glue's APP_CMD_SAVE_STATE pre-handler has discarded the
    // old state. It transfers this malloc-owned buffer to Android's owner
    // callback, not to the app's ordinary private state file.
    SavedHarbor* state=malloc(sizeof(*state));
    if(!state)log_failure("saved-instance allocation");
    *state=(SavedHarbor){kSavedMagic,1,(uint32_t)h->selected,h->instance_marker,h->frames,0};
    state->check=state_check(state);
    app->savedState=state;
    app->savedStateSize=sizeof(*state);
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor",
        "save-instance tid=%d bytes=%u lane=%u marker=%u prior_frames=%u check=%08x",
        gettid(),(unsigned)sizeof(*state),state->lane,state->marker,state->frames,state->check);
}
static void restore_instance(struct android_app* app,Harbor* h) {
    if(!app->savedState && !app->savedStateSize) {
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor",
            "restore source=file tid=%d lane=%d marker=%u",gettid(),h->selected,h->instance_marker);
        return;
    }
    if(!app->savedState||app->savedStateSize!=sizeof(SavedHarbor))
        log_failure("saved-instance extent mismatch");
    SavedHarbor state;
    // The official glue copies bytes during onCreate and owns that copy
    // until Resume. The app reads them here; it does not free them.
    memcpy(&state,app->savedState,sizeof(state));
    if(state.magic!=kSavedMagic||state.version!=1||state.lane>4||state.marker>7||
       state.check!=state_check(&state))log_failure("saved-instance contents mismatch");
    const int disk_lane=h->selected;
    h->selected=(int)state.lane;
    h->instance_marker=state.marker;
    h->animation_seed=state.frames%40;
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor",
        "restore source=instance tid=%d bytes=%u disk_lane=%d lane=%u marker=%u prior_frames=%u check=%08x",
        gettid(),(unsigned)sizeof(state),disk_lane,state.lane,state.marker,state.frames,state.check);
}
static void start_window(struct android_app* app,Harbor* h) {
    if(!app->window||h->surface!=EGL_NO_SURFACE)log_failure("window lifecycle");
    h->display=eglGetDisplay(EGL_DEFAULT_DISPLAY);
    if(h->display==EGL_NO_DISPLAY || !eglInitialize(h->display,NULL,NULL))log_failure("EGL initialize");
    const EGLint config_attrs[]={EGL_SURFACE_TYPE,EGL_WINDOW_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,
            EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_NONE};
    EGLConfig config=NULL;EGLint configs=0;
    if(!eglChooseConfig(h->display,config_attrs,&config,1,&configs)||configs!=1||!config)
        log_failure("EGL config");
    const EGLint context_attrs[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    h->context=eglCreateContext(h->display,config,EGL_NO_CONTEXT,context_attrs);
    h->surface=eglCreateWindowSurface(h->display,config,app->window,NULL);
    if(h->context==EGL_NO_CONTEXT||h->surface==EGL_NO_SURFACE||
       !eglMakeCurrent(h->display,h->surface,h->surface,h->context))log_failure("worker EGL creation");
    if(eglGetCurrentContext()!=h->context || eglGetCurrentSurface(EGL_DRAW)!=h->surface)
        log_failure("worker EGL identity");
    EGLint w=0,height=0;
    if(!eglQuerySurface(h->display,h->surface,EGL_WIDTH,&w)||
       !eglQuerySurface(h->display,h->surface,EGL_HEIGHT,&height)||w<=0||height<=0||
       ANativeWindow_getWidth(app->window)!=w || ANativeWindow_getHeight(app->window)!=height)
        log_failure("window dimensions");
    h->width=w;h->height=height;
    ++h->windows;
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker EGL window tid=%d size=%dx%d",gettid(),w,height);
}
static void end_window(Harbor* h) {
    if(h->surface==EGL_NO_SURFACE)log_failure("window teardown without creation");
    if(!eglMakeCurrent(h->display,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT)||
       eglGetCurrentContext()!=EGL_NO_CONTEXT||
       !eglDestroySurface(h->display,h->surface)||!eglDestroyContext(h->display,h->context)||
       !eglTerminate(h->display))log_failure("worker EGL teardown");
    h->context=EGL_NO_CONTEXT;h->surface=EGL_NO_SURFACE;h->display=EGL_NO_DISPLAY;
    ++h->terms;
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker EGL retired tid=%d frames=%u",gettid(),h->frames);
}
static void rectangle(int x,int y,int w,int height,unsigned r,unsigned g,unsigned b) {
    if(w<=0||height<=0)return;
    glScissor(x,y,w,height);
    glClearColor(r/255.0f,g/255.0f,b/255.0f,1.0f);
    glClear(GL_COLOR_BUFFER_BIT);
}
static void render(Harbor* h) {
    const int w=h->width, height=h->height, cell=w/5, line=height/6;
    glViewport(0,0,w,height);
    glDisable(GL_SCISSOR_TEST);
    glClearColor(11/255.0f,24/255.0f,38/255.0f,1);
    glClear(GL_COLOR_BUFFER_BIT);
    glEnable(GL_SCISSOR_TEST);
    for(int i=0;i<6;++i)
        rectangle(0,i*line/2,w,line/2,13U+(unsigned)i*3,37U+(unsigned)i*5,58U+(unsigned)i*5);
    // Horizon and quiet coastal skyline.
    rectangle(0,height/2,w,height/60,68,124,144);
    for(int i=0;i<12;++i) {
        const int b=w/12, tall=height/16+((i*7)%5)*height/45;
        rectangle(i*b+b/8,height/2+height/60,3*b/4,tall,24,49,67);
    }
    // Five destination lanterns sit in the foreground. Selection affects
    // only the actual rendered harbor, never host-provided pixels.
    static const unsigned palette[5][3]={{49,148,164},{81,185,154},{160,118,215},{216,135,104},{90,155,228}};
    for(int i=0;i<5;++i) {
        const int center=i*cell+cell/2;
        const int phase=(int)((h->frames+h->animation_seed+(unsigned)i*11)%40);
        const int lift=(phase<20?phase:40-phase)*height/2500;
        const int y=height/4+lift;
        rectangle(center-cell/5,y,2*cell/5,height/16,10,30,46);
        rectangle(center-cell/6,y+height/16,cell/3,height/8,palette[i][0],palette[i][1],palette[i][2]);
        rectangle(center-cell/12,y+height/16+height/20,cell/6,height/18,218,232,230);
        rectangle(center-cell/10,y-height/20,cell/5,height/34,30,83,105);
        // Fixed-pixel marker makes a real visible selected-lane comparison.
        if(i==h->selected)
            rectangle(center-cell/4,height/14,cell/2,height/40,247,197,94);
    }
    rectangle(w/20,7*height/8,w/6,height/80,100,175,192);
    for(unsigned i=0;i<h->visits%8;++i)
        rectangle(w/20+(int)i*w/60,7*height/8+height/50,w/100,height/40,247,197,94);
    // This mint marker belongs to saved-instance state only; the regular
    // disk record has no marker field. Every Right/Left key changes it.
    for(unsigned i=0;i<h->instance_marker;++i)
        rectangle(3*w/4+(int)i*w/35,7*height/8+height/50,w/70,height/35,114,230,198);
    glDisable(GL_SCISSOR_TEST);
    if(glGetError()!=GL_NO_ERROR||!eglSwapBuffers(h->display,h->surface))log_failure("actual worker drawing/swap");
    ++h->frames;
    if(h->frames==1)
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker first swap tid=%d selected=%d marker=%u",gettid(),h->selected,h->instance_marker);
}
static int32_t handle_input(struct android_app* app,AInputEvent* event) {
    Harbor* h=app->userData;
    if(AInputEvent_getType(event)==AINPUT_EVENT_TYPE_MOTION) {
        if(AMotionEvent_getPointerCount(event)!=1)return 0;
        const int action=AMotionEvent_getAction(event)&AMOTION_EVENT_ACTION_MASK;
        const float x=AMotionEvent_getX(event,0);
        if(action==AMOTION_EVENT_ACTION_DOWN) {h->before_drag=h->selected;h->drag=true;}
        if(!h->drag)return 0;
        if(action==AMOTION_EVENT_ACTION_CANCEL)h->selected=h->before_drag;
        else h->selected=lane(h,x);
        if(action==AMOTION_EVENT_ACTION_UP)++h->taps;
        if(action==AMOTION_EVENT_ACTION_UP||action==AMOTION_EVENT_ACTION_CANCEL)h->drag=false;
        ++h->motions;
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker motion=%d selected=%d taps=%u tid=%d",
                            action,h->selected,h->taps,gettid());
        return 1;
    }
    if(AInputEvent_getType(event)==AINPUT_EVENT_TYPE_KEY) {
        const int code=AKeyEvent_getKeyCode(event), action=AKeyEvent_getAction(event);
        if(code==AKEYCODE_ESCAPE) {
            if(action==AKEY_EVENT_ACTION_DOWN&&!h->finish_requested) {
                h->finish_requested=true;
                __android_log_print(ANDROID_LOG_INFO,"lanternharbor",
                    "worker requests ANativeActivity_finish tid=%d lane=%d marker=%u",
                    gettid(),h->selected,h->instance_marker);
                ANativeActivity_finish(app->activity);
            }
            return 1;
        }
        if(code!=AKEYCODE_DPAD_LEFT&&code!=AKEYCODE_DPAD_RIGHT)return 0;
        const int flags=AKeyEvent_getFlags(event);
        if(action==AKEY_EVENT_ACTION_DOWN && AKeyEvent_getRepeatCount(event)==0)
            h->held_dpad=code;
        if(action==AKEY_EVENT_ACTION_UP && h->held_dpad==code) {
            h->held_dpad=0;
            if(flags&AKEY_EVENT_FLAG_CANCELED)++h->canceled_keys;
            else {
                h->selected=clamp_lane(h->selected+(code==AKEYCODE_DPAD_LEFT?-1:1));++h->keys;
                h->instance_marker=h->instance_marker%7+1;
            }
        }
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker key action=%d code=%d flags=%d selected=%d tid=%d",
                            action,code,flags,h->selected,gettid());
        return 1;
    }
    return 0;
}
static void handle_cmd(struct android_app* app,int32_t cmd) {
    Harbor* h=app->userData;
    switch(cmd) {
    case APP_CMD_START: ++h->starts; break;
    case APP_CMD_INIT_WINDOW: start_window(app,h);break;
    case APP_CMD_RESUME:
        if(h->resumed)log_failure("duplicate resume");
        h->resumed=true;++h->resumes;
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker resume tid=%d frames=%u lane=%d",gettid(),h->frames,h->selected);
        break;
    case APP_CMD_PAUSE:
        if(!h->resumed)log_failure("duplicate pause");
        h->resumed=false;++h->pauses;h->held_dpad=0;
        if(h->drag) {h->selected=h->before_drag;h->drag=false;}
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker pause tid=%d frames=%u lane=%d",gettid(),h->frames,h->selected);
        break;
    case APP_CMD_GAINED_FOCUS:
        if(h->focused)log_failure("duplicate focus gain");
        h->focused=true;++h->focus_gains;
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker focus_gain tid=%d frames=%u lane=%d",gettid(),h->frames,h->selected);
        break;
    case APP_CMD_LOST_FOCUS:
        if(!h->focused)log_failure("duplicate focus loss");
        h->focused=false;++h->focus_losses;h->held_dpad=0;
        if(h->drag) {h->selected=h->before_drag;h->drag=false;}
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor","worker focus_loss tid=%d frames=%u lane=%d",gettid(),h->frames,h->selected);
        break;
    case APP_CMD_TERM_WINDOW:end_window(h);break;
    case APP_CMD_STOP:++h->stops;save(h);break;
    case APP_CMD_SAVE_STATE:save_instance(app,h);break;
    case APP_CMD_DESTROY:
        if(h->surface!=EGL_NO_SURFACE||h->starts!=h->stops||h->windows!=h->terms||
           h->resumed||h->focused||h->resumes!=h->pauses||h->focus_gains!=h->focus_losses||!h->frames)
            log_failure("lifecycle did not complete");
        save(h);
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor",
                            "worker lifecycle resumes=%u pauses=%u gains=%u losses=%u canceled_keys=%u",
                            h->resumes,h->pauses,h->focus_gains,h->focus_losses,h->canceled_keys);
        __android_log_print(ANDROID_LOG_INFO,"lanternharbor",
                            "worker destroy tid=%d frames=%u selected=%d taps=%u keys=%u motions=%u visits=%u marker=%u",
                            gettid(),h->frames,h->selected,h->taps,h->keys,h->motions,h->visits,h->instance_marker);
        break;
    default:break;
    }
}
// Actual Android configuration defaults are device-dependent. Log the
// real values; guard the two-byte NDK language/country writes, and refresh
// a separately owned configuration using the real Activity asset manager.
static void observe_config(struct android_app* app) {
    if(!app->config)log_failure("official glue configuration missing");
    AConfiguration* copy=AConfiguration_new();
    if(!copy||copy==app->config)log_failure("independent configuration missing");
    AConfiguration_fromAssetManager(copy,app->activity->assetManager);
    char language[4]={'#',1,1,'!'}, country[4]={'#',1,1,'!'};
    AConfiguration_getLanguage(copy,language+1);
    AConfiguration_getCountry(copy,country+1);
    if(language[0]!='#'||language[3]!='!'||country[0]!='#'||country[3]!='!')
        log_failure("configuration qualifier extent");
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor",
        "worker configuration orientation=%d density=%d sdk=%d language=%u,%u country=%u,%u",
        AConfiguration_getOrientation(copy),AConfiguration_getDensity(copy),AConfiguration_getSdkVersion(copy),
        (unsigned char)language[1],(unsigned char)language[2],(unsigned char)country[1],(unsigned char)country[2]);
    AConfiguration_delete(copy);
}
// A real second guest pthread owns a MONOTONIC timerfd and an epoll
// interest list for its control eventfd plus the timer. The actual app
// glue worker retains EGL ownership and receives coalesced frame ticks
// through its independently duplicated eventfd.
typedef struct {
    int control,ticks,writer,ready;
    atomic_bool active,stop;
    uint64_t emitted,drained;
} FrameClock;
_Static_assert(sizeof(struct epoll_event)==16 && offsetof(struct epoll_event,data)==8,
               "Android AArch64 epoll ABI");
static void timer_active(int timer,bool active) {
    const struct itimerspec arm=active?
        (struct itimerspec){{0,16000000},{0,16000000}}:(struct itimerspec){{0,0},{0,0}};
    struct itimerspec observed;
    if(timerfd_settime(timer,0,&arm,NULL)!=0||timerfd_gettime(timer,&observed)!=0||
       observed.it_interval.tv_sec!=0||observed.it_interval.tv_nsec!=(active?16000000:0)||
       (!active&&(observed.it_value.tv_sec!=0||observed.it_value.tv_nsec!=0)))
        log_failure("frame clock actual timer arm state");
}
static void* frame_clock(void* value) {
    FrameClock* clock=value;
    const int ep=epoll_create1(EPOLL_CLOEXEC);
    const int timer=(int)syscall(SYS_timerfd_create,CLOCK_MONOTONIC,TFD_NONBLOCK|TFD_CLOEXEC);
    const uint64_t control_id=UINT64_C(0xabcdf00111223344), timer_id=UINT64_C(0xabcdf00255667788);
    struct epoll_event control={.events=EPOLLIN,.data.u64=control_id};
    struct epoll_event expiry={.events=EPOLLIN,.data.u64=timer_id};
    if(ep<0||timer<0||epoll_ctl(ep,EPOLL_CTL_ADD,clock->control,&control)!=0||
       epoll_ctl(ep,EPOLL_CTL_ADD,timer,&expiry)!=0)
        log_failure("frame clock epoll interest");
    if(eventfd_write(clock->ready,1)!=0)log_failure("frame clock ready");
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor","frame clock started tid=%d epoll=%d timer=%d",gettid(),ep,timer);
    bool armed=false;
    unsigned waits=0;
    while(!atomic_load(&clock->stop)) {
        struct epoll_event ready[2];
        const int rc=(waits++&1)?epoll_wait(ep,ready,2,-1):(int)syscall(SYS_epoll_pwait,ep,ready,2,-1,NULL,0);
        if(rc<0) {
            if(errno==EINTR)continue;
            log_failure("frame clock epoll wait");
        }
        if(rc<1||rc>2)log_failure("frame clock epoll count");
        bool change=false,tick=false;
        for(int i=0;i<rc;++i) {
            if(ready[i].events!=EPOLLIN)log_failure("frame clock epoll readiness");
            if(ready[i].data.u64==control_id&&!change)change=true;
            else if(ready[i].data.u64==timer_id&&!tick)tick=true;
            else log_failure("frame clock epoll opaque identity");
        }
        // Control precedes timer delivery so a disarmed/rearmed cycle does not
        // publish a stale notification. Pausing actually disarms the timer.
        if(change) {
            eventfd_t count=0;
            if(eventfd_read(clock->control,&count)!=0||!count)
                log_failure("frame clock control readiness");
            const bool active=atomic_load(&clock->active)&&!atomic_load(&clock->stop);
            if(active!=armed) {timer_active(timer,active);armed=active;tick=false;}
        }
        if(tick) {
            uint64_t expirations=0;
            const ssize_t n=read(timer,&expirations,sizeof(expirations));
            if(n!=sizeof(expirations)||!expirations)log_failure("frame clock timer read");
            if(armed&&atomic_load(&clock->active)&&!atomic_load(&clock->stop)) {
                if(eventfd_write(clock->writer,expirations)!=0)log_failure("frame clock ticks");
                clock->emitted+=expirations;
            }
        }
    }
    timer_active(timer,false);
    if(epoll_ctl(ep,EPOLL_CTL_DEL,timer,NULL)!=0||epoll_ctl(ep,EPOLL_CTL_DEL,clock->control,NULL)!=0||
       close(timer)!=0||close(ep)!=0||close(clock->writer)!=0)
        log_failure("frame clock epoll/timer retirement");
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor","frame clock kernel-style descriptors retired tid=%d waits=%u",gettid(),waits);
    return NULL;
}
static void active_clock(FrameClock* clock,bool active) {
    if(atomic_exchange(&clock->active,active)!=active&&eventfd_write(clock->control,1)!=0)
        log_failure("frame clock state wake");
}
void android_main(struct android_app* app) {
    Harbor h={.display=EGL_NO_DISPLAY,.context=EGL_NO_CONTEXT,.surface=EGL_NO_SURFACE};
    app->userData=&h;
    app->onAppCmd=handle_cmd;app->onInputEvent=handle_input;
    observe_config(app);
    load_save(app,&h);
    restore_instance(app,&h);
    FrameClock clock={.control=eventfd(0,EFD_NONBLOCK|EFD_CLOEXEC),
        .ticks=eventfd(0,EFD_NONBLOCK|EFD_CLOEXEC),.ready=eventfd(0,EFD_CLOEXEC)};
    atomic_init(&clock.active,false);
    atomic_init(&clock.stop,false);
    if(clock.control<0||clock.ticks<0||clock.ready<0)
        log_failure("frame clock descriptors");
    clock.writer=dup(clock.ticks);
    if(clock.writer<0||fcntl(clock.ticks,F_GETFD)!=FD_CLOEXEC||
       fcntl(clock.writer,F_GETFD)!=0||(fcntl(clock.writer,F_GETFL)&O_NONBLOCK)==0)
        log_failure("frame clock descriptor flags");
    if(ALooper_addFd(app->looper,clock.ticks,LOOPER_ID_USER,ALOOPER_EVENT_INPUT,NULL,&clock)!=1)
        log_failure("frame clock looper registration");
    pthread_t timer;
    if(pthread_create(&timer,NULL,frame_clock,&clock)!=0)
        log_failure("frame clock worker creation");
    eventfd_t ready=0;
    if(eventfd_read(clock.ready,&ready)!=0||ready!=1||close(clock.ready)!=0)
        log_failure("frame clock worker ready read");
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor","android_main tid=%d visit=%u restored=%d",
                        gettid(),h.visits,h.selected);
    while(!app->destroyRequested) {
        int fd=-1,events=0;void* data=NULL;
        const int ident=ALooper_pollOnce(100,&fd,&events,&data);
        if(ident==LOOPER_ID_USER) {
            eventfd_t ticks=0;
            if(fd!=clock.ticks||events!=ALOOPER_EVENT_INPUT||data!=&clock||
              eventfd_read(clock.ticks,&ticks)!=0||!ticks)
                log_failure("frame clock actual looper identity");
            clock.drained+=ticks;
            if(!app->destroyRequested&&h.resumed&&h.focused&&h.surface!=EGL_NO_SURFACE)
                render(&h);
        } else if(ident>=0) {
            struct android_poll_source* source=data;
            if(!source||!source->process||source->app!=app||source->id!=ident)
                log_failure("native glue poll source identity");
            source->process(app,source);
        } else if(ident!=ALOOPER_POLL_TIMEOUT&&ident!=ALOOPER_POLL_WAKE) {
            log_failure("actual worker looper error");
        }
        active_clock(&clock,!app->destroyRequested&&h.resumed&&h.focused&&h.surface!=EGL_NO_SURFACE);
    }
    atomic_store(&clock.stop,true);
    if(eventfd_write(clock.control,1)!=0||pthread_join(timer,NULL)!=0)
        log_failure("frame clock worker join");
    if(ALooper_removeFd(app->looper,clock.ticks)!=1||close(clock.ticks)!=0||close(clock.control)!=0||
       clock.drained>clock.emitted||clock.drained<h.frames)
        log_failure("frame clock descriptor retirement");
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor",
        "frame clock retired tid=%d emitted=%llu drained=%llu drawn=%u",
        gettid(),(unsigned long long)clock.emitted,(unsigned long long)clock.drained,h.frames);
    __android_log_print(ANDROID_LOG_INFO,"lanternharbor","android_main returned tid=%d",gettid());
    // The real glue then detaches any remaining input queue, frees its
    // configuration, signals the owner, and exits its detached pthread.
}
