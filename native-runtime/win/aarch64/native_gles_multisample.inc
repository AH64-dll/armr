// A default framebuffer with multiple hardware samples cannot be read or copied
// directly by GLES. Resolve its actual color via a nearest GPU blit; don't
// substitute a no-MSAA config or a blank diagnostic. Local host work only.
namespace {
using HostBlit=void(APIENTRY*)(GLint,GLint,GLint,GLint,GLint,GLint,GLint,GLint,GLbitfield,GLenum);
HostBlit ActualBlit(){
 if(HasCoreBufferMapping())return glBlitFramebuffer;
 const auto* ext=reinterpret_cast<const char*>(glGetString(GL_EXTENSIONS));
 if(!ext)return nullptr;
 if(std::strstr(ext,"GL_ANGLE_framebuffer_blit"))return reinterpret_cast<HostBlit>(eglGetProcAddress("glBlitFramebufferANGLE"));
 if(std::strstr(ext,"GL_NV_framebuffer_blit"))return reinterpret_cast<HostBlit>(eglGetProcAddress("glBlitFramebufferNV"));
 return nullptr;
}
constexpr GLenum kReadFb=0x8ca8,kDrawFb=0x8ca9,kReadBinding=0x8caa,kDrawBinding=0x8ca6;
class ResolvedHostRead{
public:
 GLuint backing() const {return rb_;}
 bool begin(GLsizei w,GLsizei h,GLuint src=0){
  GLint samples=0;glGetIntegerv(GL_SAMPLES,&samples);if(glGetError()!=GL_NO_ERROR)return false;
  if(samples<2&&!src)return true;
  const auto blit=ActualBlit();if(!blit)return false;
  glGetIntegerv(kReadBinding,&read_);glGetIntegerv(kDrawBinding,&draw_);
  glGetIntegerv(GL_RENDERBUFFER_BINDING,&rb_before_);scissor_=glIsEnabled(GL_SCISSOR_TEST);
  if(glGetError()!=GL_NO_ERROR)return false;
  active_=true;
  glGenFramebuffers(1,&fbo_);glGenRenderbuffers(1,&rb_);
  glBindRenderbuffer(GL_RENDERBUFFER,rb_);glRenderbufferStorage(GL_RENDERBUFFER,0x8058 /*RGBA8*/,w,h);
  glBindFramebuffer(kDrawFb,fbo_);glFramebufferRenderbuffer(kDrawFb,GL_COLOR_ATTACHMENT0,GL_RENDERBUFFER,rb_);
  if(glCheckFramebufferStatus(kDrawFb)!=GL_FRAMEBUFFER_COMPLETE)return false;
  if(scissor_)glDisable(GL_SCISSOR_TEST);
  glBindFramebuffer(kReadFb,src);blit(0,0,w,h,0,0,w,h,GL_COLOR_BUFFER_BIT,GL_NEAREST);
  if(scissor_)glEnable(GL_SCISSOR_TEST);
  glBindFramebuffer(kDrawFb,draw_);glBindFramebuffer(kReadFb,fbo_);glBindRenderbuffer(GL_RENDERBUFFER,rb_before_);
  return glGetError()==GL_NO_ERROR;
 }
 bool restore(){
  if(!active_)return true;active_=false;
  glBindFramebuffer(kReadFb,read_);glBindFramebuffer(kDrawFb,draw_);glBindRenderbuffer(GL_RENDERBUFFER,rb_before_);
  if(scissor_)glEnable(GL_SCISSOR_TEST);
  if(fbo_)glDeleteFramebuffers(1,&fbo_);if(rb_)glDeleteRenderbuffers(1,&rb_);
  return glGetError()==GL_NO_ERROR;
 }
 ~ResolvedHostRead(){restore();}
private:bool active_=false;GLboolean scissor_=GL_FALSE;GLint read_=0,draw_=0,rb_before_=0;GLuint fbo_=0,rb_=0;
};
}
