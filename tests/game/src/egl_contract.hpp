// Actual NDK EGL entrypoints and a separate real guest render thread.
#pragma once
#include <EGL/egl.h>
#include <android/log.h>
#include <GLES3/gl31.h>
#include <dlfcn.h>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <initializer_list>
#include <cstring>
#include <cstdio>
#include <thread>

inline void CheckEglContract(void(*check)(const char*,bool)){
    EGLDisplay display=eglGetDisplay(EGL_DEFAULT_DISPLAY);
    EGLint major=-1,minor=-1;
    bool initialized=display!=EGL_NO_DISPLAY&&eglInitialize(display,&major,&minor);
    char version[48]{};
    std::snprintf(version,sizeof(version),"%d.%d",major,minor);
    const char* reported=initialized?eglQueryString(display,EGL_VERSION):nullptr;
    const char* extensions=initialized?eglQueryString(display,EGL_EXTENSIONS):nullptr;
    const auto query_api=reinterpret_cast<EGLenum(*)()>(dlsym(RTLD_DEFAULT,"eglQueryAPI"));
    check("egl-truthful-version-api-extension",initialized&&reported&&
        !std::strncmp(reported,version,std::strlen(version))&&extensions&&
        !std::strstr(extensions,"EGL_ANDROID_native_fence_sync")&&
        query_api&&query_api()==EGL_OPENGL_ES_API);
    const EGLint select[]={EGL_SURFACE_TYPE,EGL_WINDOW_BIT|EGL_PBUFFER_BIT,
        EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_RED_SIZE,8,EGL_CONFIG_CAVEAT,EGL_NONE,EGL_NONE};
    EGLConfig config=nullptr;
    EGLint count=-1;
    bool choice=initialized&&eglChooseConfig(display,select,&config,1,&count)&&count==1&&config;
    // Preserve the actual admitted config for subsequent calls even if a
    // driver has no non-caveated config, while reporting that mismatch.
    if(!config){eglGetConfigs(display,&config,1,&count);}
    EGLint surface_type=0,renderable=0;
    choice=choice&&eglGetConfigAttrib(display,config,EGL_SURFACE_TYPE,&surface_type)&&
        (surface_type&(EGL_WINDOW_BIT|EGL_PBUFFER_BIT))==(EGL_WINDOW_BIT|EGL_PBUFFER_BIT)&&
        eglGetConfigAttrib(display,config,EGL_RENDERABLE_TYPE,&renderable);
    check("egl-config-real-window-and-pbuffer",choice);
    const EGLint impossible[]={EGL_RED_SIZE,1000,EGL_SURFACE_TYPE,EGL_WINDOW_BIT,
        EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_NONE};
    EGLConfig sentinel=reinterpret_cast<EGLConfig>(0x1234);
    count=-1;
    bool rejected=eglChooseConfig(display,impossible,&sentinel,1,&count)&&count==0&&
        sentinel==reinterpret_cast<EGLConfig>(0x1234)&&eglGetError()==EGL_SUCCESS;
    count=-1;
    rejected=rejected&&eglGetConfigs(display,nullptr,0,&count)&&count>=1;
    // Multiple real multisample configs can be published; never assume the
    // host exposes exactly one. Check actual config handles and truncation.
    EGLConfig firsts[3]={nullptr,nullptr,reinterpret_cast<EGLConfig>(0x1234)};
    const int expected=count<2?count:2;
    rejected=rejected&&eglGetConfigs(display,firsts,2,&count)&&count==expected&&firsts[0]&&
        (count==1||(firsts[1]&&firsts[0]!=firsts[1]))&&firsts[2]==reinterpret_cast<EGLConfig>(0x1234);
    count=-1;
    rejected=rejected&&eglGetConfigs(display,&sentinel,0,&count)&&count==0&&sentinel==reinterpret_cast<EGLConfig>(0x1234);
    check("egl-config-no-match-count-canary",rejected);
    EGLint canary=917;
    const auto fake=reinterpret_cast<EGLConfig>(0x9988);
    bool invalid=!eglGetConfigAttrib(display,fake,EGL_RED_SIZE,&canary)&&canary==917&&
        eglGetError()==EGL_BAD_CONFIG&&!eglBindAPI(EGL_OPENGL_API)&&eglGetError()==EGL_BAD_PARAMETER;
    check("egl-invalid-config-and-api-errors",invalid);
    // Explicit invalid requests cannot silently create an ES2 fallback.
    const EGLint invalid_version[]={EGL_CONTEXT_CLIENT_VERSION,99,EGL_NONE};
    EGLContext bad=eglCreateContext(display,config,EGL_NO_CONTEXT,invalid_version);
    const EGLint bad_error=eglGetError();
    check("egl-context-version-not-fallback",bad==EGL_NO_CONTEXT&&bad_error==EGL_BAD_MATCH);
    if(bad!=EGL_NO_CONTEXT)eglDestroyContext(display,bad);
    const EGLint dimensions[]={EGL_WIDTH,23,EGL_HEIGHT,17,EGL_NONE};
    EGLSurface surface=eglCreatePbufferSurface(display,config,dimensions);
    EGLint width=-1,height=-1;
    bool geometry=surface!=EGL_NO_SURFACE&&eglQuerySurface(display,surface,EGL_WIDTH,&width)&&
        eglQuerySurface(display,surface,EGL_HEIGHT,&height)&&width==23&&height==17;
    check("egl-real-pbuffer-dimensions",geometry);
    const auto* current_gl=reinterpret_cast<const char*>(glGetString(GL_VERSION));
    const EGLint requested=(renderable&0x40)&&current_gl&&std::strstr(current_gl,"OpenGL ES 3.")?3:2;
    const EGLint requested_attrs[]={EGL_CONTEXT_CLIENT_VERSION,requested,EGL_NONE};
    EGLContext context=eglCreateContext(display,config,EGL_NO_CONTEXT,requested_attrs);
    EGLint actual=-1;
    bool context_ok=context!=EGL_NO_CONTEXT&&eglQueryContext(display,context,EGL_CONTEXT_CLIENT_VERSION,&actual)&&actual==requested;
    check("egl-real-context-version",context_ok);
    std::atomic<bool> pixels{false},own_error{false},retained_when_unbound{false};
    std::atomic<unsigned> observed_pixel{0};
    if(context&&surface){
        // Leave an actual layer error pending only on the owner thread.
        (void)eglGetConfigAttrib(display,fake,EGL_RED_SIZE,&canary);
        std::thread worker([&]{
            if(!eglBindAPI(EGL_OPENGL_ES_API)||!eglMakeCurrent(display,surface,surface,context))return;
            glViewport(0,0,23,17);glClearColor(0.25f,0.5f,0.75f,1.0f);glClear(GL_COLOR_BUFFER_BIT);
            GLubyte color[4]{};glReadPixels(11,8,1,1,GL_RGBA,GL_UNSIGNED_BYTE,color);
            observed_pixel=static_cast<unsigned>(color[0])|(static_cast<unsigned>(color[1])<<8)|
                (static_cast<unsigned>(color[2])<<16)|(static_cast<unsigned>(color[3])<<24);
            pixels=glGetError()==GL_NO_ERROR&&color[0]>=63&&color[0]<=64&&
                color[1]>=127&&color[1]<=128&&color[2]>=191&&color[2]<=192&&color[3]==255&&
                eglSwapBuffers(display,surface);
            own_error=eglGetError()==EGL_SUCCESS;
            GLuint texture=0;glGenTextures(1,&texture);glBindTexture(GL_TEXTURE_2D,texture);
            const bool made=texture!=0&&glIsTexture(texture)&&glGetError()==GL_NO_ERROR;
            if(made&&eglMakeCurrent(display,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT)){
                // The app intentionally has no current GL context. Android release
                // dispatch must not delete or even inspect the other context's names.
                glDeleteTextures(1,&texture);
                if(eglMakeCurrent(display,surface,surface,context)){
                    const bool still_owned=glIsTexture(texture);
                    glDeleteTextures(1,&texture);
                    retained_when_unbound=still_owned&&!glIsTexture(texture)&&glGetError()==GL_NO_ERROR;
                }
            }
            // Real eglReleaseThread must release the binding, not destroy
            // the unbound caller-owned context or surface.
            if(!eglReleaseThread())pixels=false;
        });
        worker.join();
    }
    bool owner_error=eglGetError()==EGL_BAD_CONFIG;
    check("egl-worker-pbuffer-pixels-and-errors",pixels&&own_error&&owner_error);
    check("egl-released-cleanup-preserves-object-until-rebind",retained_when_unbound);
    const unsigned rgba=observed_pixel.load();
    __android_log_print(ANDROID_LOG_INFO,"armrtest","EGL observed requested=%d driver=%d pbuffer=%dx%d rgba=%u,%u,%u,%u",
        requested,actual,width,height,rgba&255,(rgba>>8)&255,(rgba>>16)&255,(rgba>>24)&255);
    width=-1;actual=-1;
    bool survived=context&&surface&&eglQueryContext(display,context,EGL_CONTEXT_CLIENT_VERSION,&actual)&&actual==requested&&
        eglQuerySurface(display,surface,EGL_WIDTH,&width)&&width==23;
    check("egl-release-thread-retains-objects",survived);
    bool destroyed=true;
    if(context)destroyed=eglDestroyContext(display,context);
    if(surface)destroyed=eglDestroySurface(display,surface)&&destroyed;
    canary=927;
    bool stale=surface&&!eglQuerySurface(display,surface,EGL_WIDTH,&canary)&&canary==927&&eglGetError()==EGL_BAD_SURFACE;
    check("egl-retired-surface-refusal",destroyed&&stale);
    // The separately owned host context remains current on this thread.
    (void)eglGetError();
}

// Real EGL driver lifetime, including destruction while another actual
// guest render thread still has the object current.
inline void CheckEglVirtualNames(void(*check)(const char*,bool)){
    const auto d=eglGetDisplay(EGL_DEFAULT_DISPLAY);
    EGLConfig cfg=nullptr;
    EGLint n=0;
    const EGLint chooser[]={EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_NONE};
    const bool configured=d&&eglChooseConfig(d,chooser,&cfg,1,&n)&&n==1&&cfg;
    const auto owner_context=eglGetCurrentContext();
    const auto owner_surface=eglGetCurrentSurface(EGL_DRAW);
    const auto opaque=[](auto handle){
        // Diagnostic only: a guest-visible ARMR tag, never a native driver
        // address. Production game code should treat EGL names as opaque.
        return (reinterpret_cast<std::uintptr_t>(handle)>>48)==0x4547;
    };
    check("egl-virtual-root-handle-namespace",configured&&opaque(d)&&opaque(cfg)&&
        opaque(owner_context)&&opaque(owner_surface)&&d!=reinterpret_cast<EGLDisplay>(cfg)&&
        eglGetCurrentDisplay()==d);
    const EGLint context_attrs[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    const EGLint surface_attrs[]={EGL_WIDTH,9,EGL_HEIGHT,7,EGL_NONE};
    EGLContext old_context=EGL_NO_CONTEXT;
    EGLSurface old_surface=EGL_NO_SURFACE;
    bool unique=true,refusals=true;
    unsigned duplicate=0;
    std::uintptr_t seen[24]{};
    std::size_t used=0;
    if(configured)for(unsigned i=0;i<12;++i){
        auto c=eglCreateContext(d,cfg,EGL_NO_CONTEXT,context_attrs);
        auto s=eglCreatePbufferSurface(d,cfg,surface_attrs);
        if(!c||!s){unique=false;if(c)eglDestroyContext(d,c);if(s)eglDestroySurface(d,s);break;}
        for(auto value:{reinterpret_cast<std::uintptr_t>(c),reinterpret_cast<std::uintptr_t>(s)}){
            for(std::size_t j=0;j<used;++j)if(seen[j]==value){++duplicate;unique=false;break;}
            seen[used++]=value;
        }
        unique=unique&&opaque(c)&&opaque(s)&&reinterpret_cast<void*>(c)!=reinterpret_cast<void*>(s);
        if(old_context&&old_surface){
            EGLint canary=1081;
            const bool bad_context=!eglQueryContext(d,old_context,EGL_CONTEXT_CLIENT_VERSION,&canary)&&
                canary==1081&&eglGetError()==EGL_BAD_CONTEXT;
            canary=1082;
            const bool bad_surface=!eglQuerySurface(d,old_surface,EGL_WIDTH,&canary)&&
                canary==1082&&eglGetError()==EGL_BAD_SURFACE;
            refusals=refusals&&bad_context&&bad_surface;
            (void)eglGetError();
        }
        const bool context_closed=eglDestroyContext(d,c);
        const bool surface_closed=eglDestroySurface(d,s);
        unique=context_closed&&surface_closed&&unique;
        old_context=c;old_surface=s;
    }
    __android_log_print(ANDROID_LOG_INFO,"armrtest","EGL namespace generations=%zu repeated=%u",used,duplicate);
    check("egl-object-generations-never-reused",configured&&used==24&&unique&&duplicate==0&&refusals);

    auto c=configured?eglCreateContext(d,cfg,EGL_NO_CONTEXT,context_attrs):EGL_NO_CONTEXT;
    auto s=configured?eglCreatePbufferSurface(d,cfg,surface_attrs):EGL_NO_SURFACE;
    std::atomic<int> phase{0};
    std::atomic<bool> retained{false},released{false},pixel_ok{false};
    auto wait_while=[&](int value){
        for(int i=0;i<2000&&phase.load()==value;++i)
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
        return phase.load()!=value;
    };
    bool destroyed=false,dead=false;
    if(c&&s){
        std::thread render([&]{
            if(!eglBindAPI(EGL_OPENGL_ES_API)||!eglMakeCurrent(d,s,s,c)){phase=-1;return;}
            phase=1;
            if(wait_while(1)&&phase==2){
                retained=eglGetCurrentContext()==c&&eglGetCurrentSurface(EGL_DRAW)==s&&
                    eglGetCurrentSurface(EGL_READ)==s&&eglGetCurrentDisplay()==d;
                glClearColor(1,0,0,1);glClear(GL_COLOR_BUFFER_BIT);
                GLubyte p[4]{};glReadPixels(3,3,1,1,GL_RGBA,GL_UNSIGNED_BYTE,p);
                pixel_ok=glGetError()==GL_NO_ERROR&&p[0]==255&&p[1]==0&&p[2]==0&&p[3]==255;
            }
            released=eglReleaseThread()&&eglGetCurrentContext()==EGL_NO_CONTEXT&&
                eglGetCurrentSurface(EGL_DRAW)==EGL_NO_SURFACE;
            phase=3;
        });
        if(wait_while(0)&&phase==1){
            // In real EGL these objects become pending deletion, but are
            // still current on the worker until it releases its binding.
            const bool context_deleted=eglDestroyContext(d,c);
            const bool surface_deleted=eglDestroySurface(d,s);
            destroyed=context_deleted&&surface_deleted;
            EGLint canary=907;
            const bool c_refused=!eglQueryContext(d,c,EGL_CONTEXT_CLIENT_VERSION,&canary)&&
                canary==907&&eglGetError()==EGL_BAD_CONTEXT;
            canary=908;
            const bool s_refused=!eglQuerySurface(d,s,EGL_WIDTH,&canary)&&
                canary==908&&eglGetError()==EGL_BAD_SURFACE;
            dead=c_refused&&s_refused;
        }
        phase=2;render.join();
        if(!destroyed){
            (void)eglDestroyContext(d,c);
            (void)eglDestroySurface(d,s);
            (void)eglGetError();
        }
    }
    check("egl-deferred-destroy-current-identity-and-pixel",destroyed&&dead&&retained&&released&&pixel_ok);
    auto replacement=configured?eglCreateContext(d,cfg,EGL_NO_CONTEXT,context_attrs):EGL_NO_CONTEXT;
    auto replacement_surface=configured?eglCreatePbufferSurface(d,cfg,surface_attrs):EGL_NO_SURFACE;
    EGLint canary=909;
    bool stale=destroyed&&replacement&&replacement_surface&&replacement!=c&&replacement_surface!=s&&
        !eglQueryContext(d,c,EGL_CONTEXT_CLIENT_VERSION,&canary)&&canary==909&&eglGetError()==EGL_BAD_CONTEXT;
    canary=910;
    const bool stale_surface=!eglQuerySurface(d,s,EGL_WIDTH,&canary)&&canary==910&&eglGetError()==EGL_BAD_SURFACE;
    check("egl-retired-token-refusal-after-real-reallocation",stale&&stale_surface&&
        eglGetCurrentContext()==owner_context&&eglGetCurrentSurface(EGL_DRAW)==owner_surface);
    if(replacement)eglDestroyContext(d,replacement);
    if(replacement_surface)eglDestroySurface(d,replacement_surface);
    (void)eglGetError();
}
