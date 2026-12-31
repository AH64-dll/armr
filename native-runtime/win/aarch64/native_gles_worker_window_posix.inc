// Included inside namespace isomr. The SDL window belongs to the owner, while
// some native Android apps own their own rendering thread. Publish the guest
// pbuffer into a private, unshared GLES context, then have the owner display
// its texture. No CPU readback is required for normal presentation.
bool NativeGles::EnableWorkerWindow(std::string* error) {
    if(OwnerThreadId()!=owner_thread_id_ || !is_current() ||
       worker_window_context_!=EGL_NO_CONTEXT) {
        SetError(error,"worker output requires a live, unassigned owner"); return false;
    }
    const EGLint attrs[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    worker_window_context_=eglCreateContext(display_,config_,EGL_NO_CONTEXT,attrs);
    if(worker_window_context_==EGL_NO_CONTEXT) {
        SetError(error,"private worker-window compositor unavailable"); return false;
    }
    const char* output=std::getenv("ARMR_WINDOW_CAPTURE_BMP");
    worker_root_capture_done_=!output || !*output;
    if(const char* raw=std::getenv("ARMR_WINDOW_CAPTURE_INDEX")) {
        char* end=nullptr;const auto value=std::strtoul(raw,&end,10);
        if(end!=raw && !*end && value>0 && value<=1000000)worker_capture_index_=value;
    }
    return true;
}

// Make two distinct contexts agree on use of the same EGL drawable without
// forcing a CPU stall if the display offers server-side waits. A sync object
// outlives its producer binding until its consumer has queued the wait.
namespace {
class DrawableFence {
public:
    DrawableFence(EGLDisplay d,bool supported):d_(d) {
        if(supported) {
            static const auto c=reinterpret_cast<PFNEGLCREATESYNCKHRPROC>(eglGetProcAddress("eglCreateSyncKHR"));
            static const auto w=reinterpret_cast<PFNEGLWAITSYNCKHRPROC>(eglGetProcAddress("eglWaitSyncKHR"));
            static const auto dtor=reinterpret_cast<PFNEGLDESTROYSYNCKHRPROC>(eglGetProcAddress("eglDestroySyncKHR"));
            create_=c;wait_=w;destroy_=dtor;
        }
    }
    bool signal() {
        if(!create_ || !wait_ || !destroy_) { glFinish(); return true; }
        fence_=create_(d_,EGL_SYNC_FENCE_KHR,nullptr);
        if(fence_==EGL_NO_SYNC_KHR) return false;
        glFlush(); return true;
    }
    bool wait() { return fence_==EGL_NO_SYNC_KHR || wait_(d_,fence_,0)==EGL_TRUE; }
    ~DrawableFence(){ if(fence_!=EGL_NO_SYNC_KHR) (void)destroy_(d_,fence_); }
private:
    EGLDisplay d_;EGLSyncKHR fence_=EGL_NO_SYNC_KHR;
    PFNEGLCREATESYNCKHRPROC create_=nullptr; PFNEGLWAITSYNCKHRPROC wait_=nullptr;
    PFNEGLDESTROYSYNCKHRPROC destroy_=nullptr;
};
}

bool NativeGles::PublishWorkerWindow(EGLSurface surface, EGLint w,EGLint h,std::string* error) {
    if(w<=0 || h<=0 || w>4096 || h>4096 || surface==EGL_NO_SURFACE) {
        SetError(error,"invalid worker window extent");return false;
    }
    std::lock_guard lock(worker_window_mutex_);
    const auto prev=eglGetCurrentContext(), reader=eglGetCurrentSurface(EGL_READ);
    DrawableFence ready(display_,egl_fence_sync_available_&&egl_wait_sync_available_);
    DrawableFence copied(display_,egl_fence_sync_available_&&egl_wait_sync_available_);
    EGLint id=0;
    if(!eglQuerySurface(display_,surface,EGL_CONFIG_ID,&id) ||
       (!worker_root_config_id_ && !eglGetConfigAttrib(display_,config_,EGL_CONFIG_ID,&worker_root_config_id_))){
        SetError(error,"could not identify worker EGL drawable configuration");return false;
    }
    EGLContext transfer=worker_window_context_;
    if(id!=worker_root_config_id_){
        if(id!=worker_transfer_config_id_||worker_transfer_context_==EGL_NO_CONTEXT){
            EGLint attrs[]={EGL_CONFIG_ID,id,EGL_NONE}, count=0;EGLConfig cfg=nullptr;
            if(!eglChooseConfig(display_,attrs,&cfg,1,&count)||count!=1){SetError(error,"unknown worker EGL config");return false;}
            const EGLint es3[]={EGL_CONTEXT_CLIENT_VERSION,3,EGL_NONE},es2[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
            EGLContext ctx=eglCreateContext(display_,cfg,worker_window_context_,es3);
            if(ctx==EGL_NO_CONTEXT){(void)eglGetError();ctx=eglCreateContext(display_,cfg,worker_window_context_,es2);}
            if(ctx==EGL_NO_CONTEXT){SetError(error,"worker transfer context unavailable for selected EGL config");return false;}
            if(worker_transfer_context_!=EGL_NO_CONTEXT&&!eglDestroyContext(display_,worker_transfer_context_)){
                (void)eglDestroyContext(display_,ctx);SetError(error,"could not retire old worker transfer context");return false;
            }
            worker_transfer_context_=ctx;worker_transfer_config_id_=id;worker_transfer_fbo_=0;
        }
        transfer=worker_transfer_context_;
    }
    // Resolve in the guest context, then cross the share-group boundary using
    // one EGLImage sibling. The compositor never obtains access to guest GL names.
    const GLuint source=WindowDefault();
    using ImgTarget=void(APIENTRY*)(GLenum,void*);
    const auto image_target=reinterpret_cast<ImgTarget>(eglGetProcAddress("glEGLImageTargetTexture2DOES"));
    const auto create_image=reinterpret_cast<PFNEGLCREATEIMAGEKHRPROC>(eglGetProcAddress("eglCreateImageKHR"));
    const auto free_image=reinterpret_cast<PFNEGLDESTROYIMAGEKHRPROC>(eglGetProcAddress("eglDestroyImageKHR"));
    struct Image{EGLDisplay d;PFNEGLDESTROYIMAGEKHRPROC destroy;EGLImageKHR handle=EGL_NO_IMAGE_KHR;
       ~Image(){if(handle!=EGL_NO_IMAGE_KHR)destroy(d,handle);}} image{display_,free_image};
    if(source){
       if(!create_image||!free_image||!image_target){SetError(error,"worker multisample image transfer unavailable");return false;}
       HarvestGuestGlErrors(); // keep pre-existing guest errors observable on unsampled presentation frames
       ResolvedHostRead rr;
       if(!rr.begin(w,h,source)||!rr.backing()){SetError(error,"worker multisample color resolve failed");return false;}
       EGLint preserve[]={EGL_IMAGE_PRESERVED_KHR,EGL_TRUE,EGL_NONE};
       image.handle=create_image(display_,prev,EGL_GL_RENDERBUFFER_KHR,reinterpret_cast<EGLClientBuffer>(static_cast<uintptr_t>(rr.backing())),preserve);
       if(image.handle==EGL_NO_IMAGE_KHR||!rr.restore()){SetError(error,"worker resolved color export failed");return false;}
    }
    if(!ready.signal() || !eglMakeCurrent(display_,surface,surface,transfer)) {
        SetError(error,"failed to acquire worker drawable for composition");return false;
    }
    bool ok=ready.wait();
    if(ok) {
        if(!worker_window_tex_) {
            glGenTextures(1,&worker_window_tex_);
            glBindTexture(GL_TEXTURE_2D,worker_window_tex_);
            glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
            glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
            glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_EDGE);
            glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_EDGE);
        }
        glBindTexture(GL_TEXTURE_2D,worker_window_tex_);
        GLint samples=0;glGetIntegerv(GL_SAMPLES,&samples);
        if(source){image_target(GL_TEXTURE_2D,image.handle);}
        else if(samples>1){
            const auto blit=ActualBlit();
            if(!blit)ok=false;
            else{
                if(worker_texture_w_!=w||worker_texture_h_!=h)glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,w,h,0,GL_RGBA,GL_UNSIGNED_BYTE,nullptr);
                auto& target=transfer==worker_window_context_?worker_root_transfer_fbo_:worker_transfer_fbo_;
                if(!target)glGenFramebuffers(1,&target);
                glBindFramebuffer(kDrawFb,target);
                glFramebufferTexture2D(kDrawFb,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,worker_window_tex_,0);
                ok=glCheckFramebufferStatus(kDrawFb)==GL_FRAMEBUFFER_COMPLETE;
                if(ok){glBindFramebuffer(kReadFb,0);blit(0,0,w,h,0,0,w,h,GL_COLOR_BUFFER_BIT,GL_NEAREST);}
                glBindFramebuffer(kDrawFb,0);
            }
        } else if(worker_texture_w_!=w || worker_texture_h_!=h) {
            glCopyTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,0,0,w,h,0);
        } else {
            glCopyTexSubImage2D(GL_TEXTURE_2D,0,0,0,0,0,w,h);
        }
        ok=ok && glGetError()==GL_NO_ERROR && copied.signal();
    }
    // The private context is released before the owner can borrow it; the
    // guest's program, texture bindings, FBO and pixel stores were untouched.
    if(!eglMakeCurrent(display_,surface,reader,prev)) {
        SetError(error,"failed to restore worker EGL binding");return false;
    }
    if(!ok || !copied.wait()) {SetError(error,"failed to copy worker window pixels");return false;}
    worker_texture_w_=w;worker_texture_h_=h;++worker_published_;
    return true;
}

bool NativeGles::DrainWorkerWindow(std::string* error) {
    if(OwnerThreadId()!=owner_thread_id_){SetError(error,"worker presentation requires window owner");return false;}
    std::lock_guard lock(worker_window_mutex_);
    if(worker_window_context_==EGL_NO_CONTEXT || worker_published_==worker_displayed_)return true;
    const auto previous=eglGetCurrentContext(),draw=eglGetCurrentSurface(EGL_DRAW),read=eglGetCurrentSurface(EGL_READ);
    if(!eglMakeCurrent(display_,surface_,surface_,worker_window_context_)) {
        SetError(error,"failed to acquire the host window for worker pixels");return false;
    }
    const auto paint=[&] {
        if(!worker_window_program_) {
            const char* vs="attribute vec2 p;varying vec2 uv;void main(){uv=p*0.5+0.5;gl_Position=vec4(p,0.,1.);}";
            const char* fs="precision mediump float;uniform sampler2D t;varying vec2 uv;void main(){gl_FragColor=texture2D(t,uv);}";
            auto compile=[](GLenum type,const char* text){GLuint s=glCreateShader(type);glShaderSource(s,1,&text,nullptr);glCompileShader(s);GLint ok=0;glGetShaderiv(s,GL_COMPILE_STATUS,&ok);if(!ok){glDeleteShader(s);return GLuint{};}return s;};
            const GLuint v=compile(GL_VERTEX_SHADER,vs),f=compile(GL_FRAGMENT_SHADER,fs);
            if(!v || !f){if(v)glDeleteShader(v);if(f)glDeleteShader(f);return false;}
            worker_window_program_=glCreateProgram();glAttachShader(worker_window_program_,v);glAttachShader(worker_window_program_,f);
            glBindAttribLocation(worker_window_program_,0,"p");glLinkProgram(worker_window_program_);
            glDeleteShader(v);glDeleteShader(f);GLint linked=0;glGetProgramiv(worker_window_program_,GL_LINK_STATUS,&linked);
            if(!linked)return false;
            glUseProgram(worker_window_program_);glUniform1i(glGetUniformLocation(worker_window_program_,"t"),0);
            const GLfloat verts[]={-1,-1,1,-1,-1,1,1,1};
            glGenBuffers(1,&worker_window_vertices_);glBindBuffer(GL_ARRAY_BUFFER,worker_window_vertices_);
            glBufferData(GL_ARRAY_BUFFER,sizeof verts,verts,GL_STATIC_DRAW);
            glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,nullptr);
        }
        EGLint width=0,height=0;
        if(!eglQuerySurface(display_,surface_,EGL_WIDTH,&width) || !eglQuerySurface(display_,surface_,EGL_HEIGHT,&height) ||
           width<=0 || height<=0 || width>8192 || height>8192)return false;
        glViewport(0,0,width,height);glBindTexture(GL_TEXTURE_2D,worker_window_tex_);
        glDrawArrays(GL_TRIANGLE_STRIP,0,4);if(glGetError()!=GL_NO_ERROR)return false;
        // Independent output evidence, sampled on request only and before swapping.
        if(!worker_root_capture_done_ && worker_published_>=worker_capture_index_) {
            if(static_cast<std::uint64_t>(width)*height>16777216)return false;
            std::vector<std::uint8_t> image;
            try{image.resize(static_cast<std::size_t>(width)*height*4);}catch(const std::bad_alloc&){return false;}
            glReadPixels(0,0,width,height,GL_RGBA,GL_UNSIGNED_BYTE,image.data());
            if(glGetError()!=GL_NO_ERROR || !CaptureRequestedFrame(L"ARMR_WINDOW_CAPTURE_BMP","composited-window",image,width,height,error))return false;
            std::fprintf(stderr,"ARMR_WORKER_WINDOW capture_serial=%zu\n",worker_published_);
            worker_root_capture_done_=true;
        }
        return eglSwapBuffers(display_,surface_)==EGL_TRUE;
    };
    const bool ok=paint();
    if(!eglMakeCurrent(display_,draw,read,previous)){SetError(error,"failed to restore owner EGL binding");return false;}
    if(!ok){SetError(error,"failed to present private worker texture to host window");return false;}
    if(!worker_displayed_)std::fprintf(stderr,"ARMR_WORKER_WINDOW first output source=%dx%d root=%dx%d gpu_texture=1\n",worker_texture_w_,worker_texture_h_,surface_width_,surface_height_);
    worker_displayed_=worker_published_; ++worker_window_swaps_;
    return true;
}
