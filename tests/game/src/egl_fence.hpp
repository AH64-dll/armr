#pragma once
#include "gles_draw_buffers.hpp"
#include <EGL/eglext.h>
#include <atomic>
#include <chrono>
#include <thread>
namespace armr_testgame {
inline void CheckEglFences(void(*check)(const char*,bool)) {
    const EGLDisplay d=eglGetDisplay(EGL_DEFAULT_DISPLAY);
    const char* ext=eglQueryString(d,EGL_EXTENSIONS);
    const bool fenceAdvertised=ext&&std::strstr(ext,"EGL_KHR_fence_sync");
    const bool waitAdvertised=ext&&std::strstr(ext,"EGL_KHR_wait_sync");
    const auto create=DrawBufferProc<PFNEGLCREATESYNCKHRPROC>("eglCreateSyncKHR");
    const auto destroy=DrawBufferProc<PFNEGLDESTROYSYNCKHRPROC>("eglDestroySyncKHR");
    const auto clientWait=DrawBufferProc<PFNEGLCLIENTWAITSYNCKHRPROC>("eglClientWaitSyncKHR");
    const auto get=DrawBufferProc<PFNEGLGETSYNCATTRIBKHRPROC>("eglGetSyncAttribKHR");
    const auto serverWait=DrawBufferProc<PFNEGLWAITSYNCKHRPROC>("eglWaitSyncKHR");
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_EGL_FENCE advertised=%d wait=%d complete=%d",
        fenceAdvertised,waitAdvertised,create&&destroy&&clientWait&&get);
    // An actually unavailable driver extension is a supported boundary,
    // not a manufactured success or required backend-specific feature.
    if(!fenceAdvertised){
        check("egl-fence-unavailable-consistent",!create&&!destroy&&!clientWait&&!get&&!serverWait&&!waitAdvertised);
        return;
    }
    if(!create||!destroy||!clientWait||!get||waitAdvertised!=static_cast<bool>(serverWait)){
        check("egl-fence-extension-consistency",false);return;
    }
    check("egl-fence-extension-consistency",eglGetError()==EGL_SUCCESS);
    const EGLint none[]={EGL_NONE};
    std::array<std::uintptr_t,16> names{};unsigned count=0,pairs=0;bool valid=true;
    for(unsigned i=0;i<names.size();++i){
        auto sync=create(d,EGL_SYNC_FENCE_KHR,i%2?none:nullptr);
        if(!sync){valid=false;break;}
        auto token=reinterpret_cast<std::uintptr_t>(sync);
        valid=valid&&(token>>48)==0x4547;
        for(unsigned j=0;j<count;++j)if(names[j]==token)++pairs;
        names[count++]=token;
        valid=destroy(d,sync)&&eglGetError()==EGL_SUCCESS&&valid;
    }
    check("egl-fence-generation-identity",valid&&count==names.size()&&pairs==0);
    const EGLint bad[]={EGL_WIDTH,4,EGL_NONE};
    const bool badAttrs=create(d,EGL_SYNC_FENCE_KHR,bad)==EGL_NO_SYNC_KHR&&eglGetError()==EGL_BAD_ATTRIBUTE;
    const bool badType=create(d,0x3144,nullptr)==EGL_NO_SYNC_KHR&&eglGetError()==EGL_BAD_PARAMETER;
    check("egl-fence-type-attribute-refusal",badAttrs&&badType);
    auto sync=create(d,EGL_SYNC_FENCE_KHR,none);glFlush();
    const size_t page=static_cast<size_t>(sysconf(_SC_PAGESIZE));
    auto* mem=page?static_cast<uint8_t*>(mmap(nullptr,page*2,PROT_READ|PROT_WRITE,
        MAP_PRIVATE|MAP_ANONYMOUS,-1,0)):static_cast<uint8_t*>(MAP_FAILED);
    const bool guarded=mem!=MAP_FAILED&&mprotect(mem+page,page,PROT_NONE)==0;
    if(guarded&&sync){
        auto* scalar=reinterpret_cast<EGLint*>(mem+page-4);
        *scalar=-1;
        const bool type=get(d,sync,EGL_SYNC_TYPE_KHR,scalar)&&*scalar==EGL_SYNC_FENCE_KHR&&eglGetError()==EGL_SUCCESS;
        *scalar=-1;
        const bool cond=get(d,sync,EGL_SYNC_CONDITION_KHR,scalar)&&*scalar==EGL_SYNC_PRIOR_COMMANDS_COMPLETE_KHR&&eglGetError()==EGL_SUCCESS;
        check("egl-fence-exact-guarded-scalar",type&&cond);
    }else check("egl-fence-exact-guarded-scalar",false);
    if(mem!=MAP_FAILED)munmap(mem,page*2);
    // Logical guest termination cannot destroy a live native fence or
    // silently reactivate a retired identity while the private display stays.
    const bool blockedTerminate=sync&&!eglTerminate(d)&&eglGetError()==EGL_BAD_ACCESS&&eglGetCurrentDisplay()==d;
    check("egl-fence-terminate-with-live-refusal",blockedTerminate);
    const bool erased=sync&&destroy(d,sync)&&eglGetError()==EGL_SUCCESS;
    EGLint sentinel=1238;
    const bool stale=!get(d,sync,EGL_SYNC_STATUS_KHR,&sentinel)&&eglGetError()==EGL_BAD_PARAMETER&&sentinel==1238;
    const bool forged=clientWait(d,reinterpret_cast<EGLSyncKHR>(eglGetCurrentContext()),0,0)==EGL_FALSE&&eglGetError()==EGL_BAD_PARAMETER;
    check("egl-fence-stale-and-wrong-kind",erased&&stale&&forged);

    EGLConfig cfg=nullptr;EGLint n=0;
    const EGLint choose[]={EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_NONE};
    const EGLint attrs[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    const EGLint size[]={EGL_WIDTH,4,EGL_HEIGHT,4,EGL_NONE};
    const bool configured=eglChooseConfig(d,choose,&cfg,1,&n)&&n==1&&cfg;
    const EGLContext c=configured?eglCreateContext(d,cfg,eglGetCurrentContext(),attrs):EGL_NO_CONTEXT;
    const EGLSurface p=configured?eglCreatePbufferSurface(d,cfg,size):EGL_NO_SURFACE;
    std::atomic<int> phase{0};
    std::atomic<std::uintptr_t> token{0};std::atomic<GLuint> texture{0};
    std::atomic<bool> retired{false},released{false};
    auto waitPhase=[&](int v){
        for(int i=0;i<2000&&phase.load()==v;++i)std::this_thread::sleep_for(std::chrono::milliseconds(1));
        return phase.load()!=v;
    };
    bool synchronized=false,pixelPass=false;
    if(c&&p){
        std::thread worker([&]{
            if(!eglBindAPI(EGL_OPENGL_ES_API)||!eglMakeCurrent(d,p,p,c)){phase=-1;return;}
            GLuint tx=0,fb=0;glGenTextures(1,&tx);glBindTexture(GL_TEXTURE_2D,tx);
            glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
            glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,4,4,0,GL_RGBA,GL_UNSIGNED_BYTE,nullptr);
            glGenFramebuffers(1,&fb);glBindFramebuffer(GL_FRAMEBUFFER,fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,tx,0);
            const bool complete=glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE;
            glViewport(0,0,4,4);glClearColor(.75f,.25f,.5f,1.f);glClear(GL_COLOR_BUFFER_BIT);
            auto sent=create(d,EGL_SYNC_FENCE_KHR,nullptr);glFlush();
            if(complete&&sent&&glGetError()==GL_NO_ERROR&&eglGetError()==EGL_SUCCESS){
                token=reinterpret_cast<std::uintptr_t>(sent);texture=tx;phase=1;
                if(waitPhase(1)&&phase==2){
                    EGLint canary=78;
                    retired=!get(d,sent,EGL_SYNC_STATUS_KHR,&canary)&&eglGetError()==EGL_BAD_PARAMETER&&canary==78;
                }
            }else{if(sent)destroy(d,sent);phase=-1;}
            glBindFramebuffer(GL_FRAMEBUFFER,0);glDeleteFramebuffers(1,&fb);glDeleteTextures(1,&tx);
            released=eglReleaseThread();phase=3;
        });
        if(waitPhase(0)&&phase==1){
            auto incoming=reinterpret_cast<EGLSyncKHR>(token.load());
            EGLint status=EGL_TIMEOUT_EXPIRED_KHR;
            for(int i=0;i<10&&status==EGL_TIMEOUT_EXPIRED_KHR;++i)status=clientWait(d,incoming,0,10000000ULL);
            EGLint state=0;
            synchronized=status==EGL_CONDITION_SATISFIED_KHR&&get(d,incoming,EGL_SYNC_STATUS_KHR,&state)&&
                state==EGL_SIGNALED_KHR&&eglGetError()==EGL_SUCCESS;
            if(serverWait)synchronized=serverWait(d,incoming,0)&&eglGetError()==EGL_SUCCESS&&synchronized;
            GLuint fb=0;glGenFramebuffers(1,&fb);glBindFramebuffer(GL_FRAMEBUFFER,fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,texture.load(),0);
            const bool complete=glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE;
            std::array<uint8_t,4> seen{};glReadPixels(2,2,1,1,GL_RGBA,GL_UNSIGNED_BYTE,seen.data());
            __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_EGL_FENCE_PIXEL rgba=%u,%u,%u,%u",
                seen[0],seen[1],seen[2],seen[3]);
            pixelPass=complete&&glGetError()==GL_NO_ERROR&&seen==std::array<uint8_t,4>{191,64,128,255};
            glBindFramebuffer(GL_FRAMEBUFFER,0);glDeleteFramebuffers(1,&fb);
            pixelPass=destroy(d,incoming)&&eglGetError()==EGL_SUCCESS&&pixelPass;
        }
        phase=2;worker.join();
    }
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_EGL_FENCE_WORKER synced=%d pixel=%d retired=%d released=%d",
        synchronized,pixelPass,retired.load(),released.load());
    check("egl-fence-real-shared-worker",synchronized&&pixelPass&&retired&&released);
    if(c)eglDestroyContext(d,c);
    if(p)eglDestroySurface(d,p);
}
}
