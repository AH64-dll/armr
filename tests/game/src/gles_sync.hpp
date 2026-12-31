#pragma once
#include "gles_draw_buffers.hpp"
#include <atomic>
#include <chrono>
#include <thread>

namespace armr_testgame {
inline void CheckSyncObjects(void(*check)(const char*,bool)) {
    const auto* version=reinterpret_cast<const char*>(glGetString(GL_VERSION));
    const bool es3=version&&std::strncmp(version,"OpenGL ES ",10)==0&&version[10]>='3';
    const auto fence=DrawBufferProc<decltype(&::glFenceSync)>("glFenceSync");
    const auto wait=DrawBufferProc<decltype(&::glClientWaitSync)>("glClientWaitSync");
    const auto serverWait=DrawBufferProc<decltype(&::glWaitSync)>("glWaitSync");
    const auto erase=DrawBufferProc<decltype(&::glDeleteSync)>("glDeleteSync");
    const auto exists=DrawBufferProc<decltype(&::glIsSync)>("glIsSync");
    const auto query=DrawBufferProc<decltype(&::glGetSynciv)>("glGetSynciv");
    if(!es3){check("gles-sync-older-profile",!fence&&!wait&&!serverWait&&!erase&&!exists&&!query);return;}
    if(!fence||!wait||!serverWait||!erase||!exists||!query){check("gles-sync-core",false);return;}
    unsigned repeated=0,count=0;bool opaque=true,valid=true;
    std::array<std::uintptr_t,24> generations{};
    for(unsigned i=0;i<generations.size();++i){
        const GLsync s=fence(GL_SYNC_GPU_COMMANDS_COMPLETE,0);
        if(!s||glGetError()!=GL_NO_ERROR){valid=false;break;}
        const auto token=reinterpret_cast<std::uintptr_t>(s);
        opaque=opaque&&(token>>48)==0x5359;
        for(unsigned j=0;j<count;++j)if(generations[j]==token)++repeated;
        generations[count++]=token;
        valid=valid&&exists(s)==GL_TRUE&&glGetError()==GL_NO_ERROR;
        erase(s);valid=valid&&glGetError()==GL_NO_ERROR;
    }
    // Only counts are logged, never the previous native handle value.
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_SYNC_GENERATIONS count=%u repeated=%u opaque=%d",
        count,repeated,opaque);
    check("gles-sync-virtual-generations",valid&&opaque&&count==generations.size()&&repeated==0);
    // Baseline does not call any forged/retired raw driver pointer, even
    // if Mesa happened to recycle every valid fence.
    if(!valid||!opaque||count!=generations.size()||repeated)return;
    GLsync s=fence(GL_SYNC_GPU_COMMANDS_COMPLETE,0);
    const size_t page=static_cast<size_t>(sysconf(_SC_PAGESIZE));
    auto* mem=page?static_cast<uint8_t*>(mmap(nullptr,page*2,PROT_READ|PROT_WRITE,
        MAP_PRIVATE|MAP_ANONYMOUS,-1,0)):static_cast<uint8_t*>(MAP_FAILED);
    const bool guarded=mem!=MAP_FAILED&&mprotect(mem+page,page,PROT_NONE)==0;
    if(guarded&&s){
        auto* word=reinterpret_cast<GLint*>(mem+page-4);
        GLsizei sizes[3]={-17,-1,-18};
        query(s,GL_SYNC_CONDITION,4096,&sizes[1],word);
        const bool exact=*word==GL_SYNC_GPU_COMMANDS_COMPLETE&&sizes[0]==-17&&sizes[1]==1&&
            sizes[2]==-18&&glGetError()==GL_NO_ERROR;
        query(s,GL_OBJECT_TYPE,1,nullptr,word);
        check("gles-sync-query-guard",exact&&*word==GL_SYNC_FENCE&&glGetError()==GL_NO_ERROR);
        sizes[1]=-1;*word=1003;
        query(s,GL_SYNC_STATUS,0,&sizes[1],word);
        const auto emptyError=glGetError();
        __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_SYNC_EMPTY length=%d value=%d error=%u",sizes[1],*word,emptyError);
        check("gles-sync-empty-query",(sizes[1]==0||sizes[1]==1)&&*word==1003&&emptyError==GL_NO_ERROR);
    } else {check("gles-sync-query-guard",false);check("gles-sync-empty-query",false);}
    if(mem!=MAP_FAILED)munmap(mem,page*2);
    erase(s);
    const bool stale=!exists(s)&&glGetError()==GL_NO_ERROR&&wait(s,0,0)==GL_WAIT_FAILED&&glGetError()==GL_INVALID_VALUE;
    GLint canary=181;
    query(s,GL_SYNC_STATUS,1,nullptr,&canary);
    check("gles-sync-stale-refusal",stale&&glGetError()==GL_INVALID_VALUE&&canary==181);
    erase(nullptr);
    const auto invalid=reinterpret_cast<GLsync>(static_cast<std::uintptr_t>(1));
    const bool guessed=!exists(invalid)&&glGetError()==GL_NO_ERROR;
    erase(invalid);
    check("gles-sync-guessed-refusal",guessed&&glGetError()==GL_INVALID_VALUE);

    const auto d=eglGetDisplay(EGL_DEFAULT_DISPLAY);EGLConfig cfg=nullptr;EGLint n=0;
    const EGLint choose[]={EGL_RENDERABLE_TYPE,0x40,EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_NONE};
    const EGLint attrs[]={EGL_CONTEXT_CLIENT_VERSION,3,EGL_NONE};
    const EGLint size[]={EGL_WIDTH,4,EGL_HEIGHT,4,EGL_NONE};
    const bool configured=d&&eglChooseConfig(d,choose,&cfg,1,&n)&&n==1&&cfg;
    EGLContext c=configured?eglCreateContext(d,cfg,eglGetCurrentContext(),attrs):EGL_NO_CONTEXT;
    EGLSurface p=configured?eglCreatePbufferSurface(d,cfg,size):EGL_NO_SURFACE;
    std::atomic<int> phase{0};
    std::atomic<GLuint> sharedTexture{0};
    std::atomic<std::uintptr_t> token{0};
    std::atomic<bool> released{false},retired{false};
    auto waitPhase=[&](int v){
        for(int t=0;t<2000&&phase.load()==v;++t)std::this_thread::sleep_for(std::chrono::milliseconds(1));
        return phase.load()!=v;
    };
    bool pixelPass=false,signaled=false;
    if(c&&p) {
        std::thread worker([&]{
            if(!eglBindAPI(EGL_OPENGL_ES_API)||!eglMakeCurrent(d,p,p,c)){phase=-1;return;}
            GLuint tx=0,fb=0;glGenTextures(1,&tx);glBindTexture(GL_TEXTURE_2D,tx);
            glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
            glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
            glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,4,4,0,GL_RGBA,GL_UNSIGNED_BYTE,nullptr);
            glGenFramebuffers(1,&fb);glBindFramebuffer(GL_FRAMEBUFFER,fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,tx,0);
            const bool complete=glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE;
            glViewport(0,0,4,4);glClearColor(.25f,.75f,.5f,1);glClear(GL_COLOR_BUFFER_BIT);
            const GLsync sent=fence(GL_SYNC_GPU_COMMANDS_COMPLETE,0);glFlush();
            if(complete&&sent&&glGetError()==GL_NO_ERROR){
                sharedTexture=tx;token=reinterpret_cast<std::uintptr_t>(sent);
                phase=1;
                if(waitPhase(1)&&phase==2)retired=!exists(sent)&&glGetError()==GL_NO_ERROR;
            }else{if(sent)erase(sent);phase=-1;}
            glBindFramebuffer(GL_FRAMEBUFFER,0);glDeleteFramebuffers(1,&fb);glDeleteTextures(1,&tx);
            released=eglReleaseThread();phase=3;
        });
        if(waitPhase(0)&&phase==1){
            GLsync incoming=reinterpret_cast<GLsync>(token.load());
            GLenum status=GL_TIMEOUT_EXPIRED;
            for(int i=0;i<10&&status==GL_TIMEOUT_EXPIRED;++i)status=wait(incoming,0,10000000ULL);
            GLint state=0;query(incoming,GL_SYNC_STATUS,1,nullptr,&state);
            signaled=(status==GL_ALREADY_SIGNALED||status==GL_CONDITION_SATISFIED)&&
                state==GL_SIGNALED&&glGetError()==GL_NO_ERROR;
            serverWait(incoming,0,GL_TIMEOUT_IGNORED);
            GLuint fb=0;glGenFramebuffers(1,&fb);glBindFramebuffer(GL_FRAMEBUFFER,fb);
            glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,sharedTexture.load(),0);
            const bool complete=glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE;
            std::array<uint8_t,4> seen{};glReadPixels(2,2,1,1,GL_RGBA,GL_UNSIGNED_BYTE,seen.data());
            __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_SYNC_WORKER_PIXEL rgba=%u,%u,%u,%u",
                seen[0],seen[1],seen[2],seen[3]);
            pixelPass=complete&&glGetError()==GL_NO_ERROR&&seen==std::array<uint8_t,4>{64,191,128,255};
            glBindFramebuffer(GL_FRAMEBUFFER,0);glDeleteFramebuffers(1,&fb);
            erase(incoming);pixelPass=pixelPass&&glGetError()==GL_NO_ERROR;
        }
        phase=2;worker.join();
    }
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_SYNC_WORKER signaled=%d pixel=%d retired=%d released=%d",
        signaled,pixelPass,retired.load(),released.load());
    check("gles-sync-real-shared-worker-fence",signaled&&pixelPass&&retired&&released);
    if(c)eglDestroyContext(d,c);
    if(p)eglDestroySurface(d,p);
}
}
