// Linux's isolated worker compositor draws into a pbuffer. Some EGL drivers
// advertise multisampled pbuffers yet silently discard resolves from their
// default framebuffer. Use a real per-context multisample color/depth target
// for guest windows. Validate sample count and preserve unrelated bindings.
// No guest image is replaced by host artwork; the guest still draws every pixel.
bool NativeGles::SetWorkerDrawable(std::uint64_t token,bool window,std::string* error){
 const auto ctx=eglGetCurrentContext(); const auto surf=eglGetCurrentSurface(EGL_DRAW);
 EGLint id=0,count=0,samples=0,w=0,h=0;
 if(window){
  EGLint attrs[]={EGL_CONFIG_ID,0,EGL_NONE};EGLConfig cfg=nullptr;
  if(!eglQuerySurface(display_,surf,EGL_CONFIG_ID,&id))return false;attrs[1]=id;
  if(!eglChooseConfig(display_,attrs,&cfg,1,&count)||count!=1||
     !eglGetConfigAttrib(display_,cfg,EGL_SAMPLES,&samples)){SetError(error,"cannot inspect worker window sample count");return false;}
 }
 if(samples<2 && !active_window_alias.fbo){active_window_alias={};return true;}
 const auto state=CurrentVertexContext();
 if(!state){SetError(error,"worker context state unavailable");return false;}
 HarvestGuestGlErrors();
 GLint draw=0,read=0,rb=0;glGetIntegerv(kDrawBinding,&draw);glGetIntegerv(kReadBinding,&read);
 glGetIntegerv(GL_RENDERBUFFER_BINDING,&rb);if(glGetError()!=GL_NO_ERROR){SetError(error,"worker multisample binding state unavailable");return false;}
 auto is_default=[&](GLint n){return !n || std::any_of(state->msaa_windows.begin(),state->msaa_windows.end(),[&](const auto& v){return v.second.fbo==static_cast<GLuint>(n);});};
 const bool swapdraw=is_default(draw),swapread=is_default(read);
 std::size_t used=0;
 for(auto it=state->msaa_windows.begin();it!=state->msaa_windows.end();){
  if(it->first!=token&&!armr_egl_resolve_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,it->first)){
    glDeleteFramebuffers(1,&it->second.fbo);it=state->msaa_windows.erase(it);
  }else{used+=it->second.cost;++it;}
 }
 GLuint alias=0;
 if(samples>1){
  if(auto i=state->msaa_windows.find(token);i!=state->msaa_windows.end())alias=i->second.fbo;
  if(!alias){
   if(!eglQuerySurface(display_,surf,EGL_WIDTH,&w)||!eglQuerySurface(display_,surf,EGL_HEIGHT,&h)||
      w<1||h<1||w>4096||h>4096||samples>16){SetError(error,"worker multisample extent unsupported");return false;}
   const std::size_t cost=static_cast<std::size_t>(w)*h*samples*8;
   if(state->msaa_windows.size()>=8||cost>128u*1024*1024||used>128u*1024*1024-cost){SetError(error,"worker multisample allocation exceeds budget");return false;}
   using Storage=void(APIENTRY*)(GLenum,GLsizei,GLenum,GLsizei,GLsizei);
   const auto store=reinterpret_cast<Storage>(eglGetProcAddress("glRenderbufferStorageMultisample"));
   if(!ActualBlit()||!store){SetError(error,"worker multisample storage or resolve not available");return false;}
   GLuint r[2]={};glGenFramebuffers(1,&alias);glGenRenderbuffers(2,r);glBindFramebuffer(GL_FRAMEBUFFER,alias);
   glBindRenderbuffer(GL_RENDERBUFFER,r[0]);store(GL_RENDERBUFFER,samples,0x8058,w,h);
   GLint allocated=0;glGetRenderbufferParameteriv(GL_RENDERBUFFER,0x8cab,&allocated);
   glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_RENDERBUFFER,r[0]);
   glBindRenderbuffer(GL_RENDERBUFFER,r[1]);store(GL_RENDERBUFFER,samples,0x88f0,w,h);
   glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_DEPTH_ATTACHMENT,GL_RENDERBUFFER,r[1]);
   glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_STENCIL_ATTACHMENT,GL_RENDERBUFFER,r[1]);
   bool ok=alias&&r[0]&&r[1]&&allocated==samples&&glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE;
   glBindFramebuffer(kDrawFb,draw);glBindFramebuffer(kReadFb,read);glBindRenderbuffer(GL_RENDERBUFFER,rb);
   // Names are deleted while this framebuffer is unbound; it retains both
   // attachments. Destroying the context or private FBO releases storage.
   glDeleteRenderbuffers(2,r);ok=ok && glGetError()==GL_NO_ERROR;
   if(!ok){if(alias)glDeleteFramebuffers(1,&alias);SetError(error,"driver did not allocate requested worker multisampling");return false;}
   try{state->msaa_windows.emplace(token,VertexContext::MsaaWindow{alias,cost});}
   catch(...){glDeleteFramebuffers(1,&alias);SetError(error,"worker multisample bookkeeping allocation failed");return false;}
   std::fprintf(stderr,"ARMR_WORKER_MSAA samples=%d allocated=%d extent=%dx%d\n",samples,allocated,w,h);
  }
 }
 active_window_alias=WindowAlias{ctx,surf,alias};
 if(swapdraw)glBindFramebuffer(kDrawFb,alias);if(swapread)glBindFramebuffer(kReadFb,alias);
 if(glGetError()!=GL_NO_ERROR){SetError(error,"could not restore logical worker framebuffer");return false;}
 return true;
}
