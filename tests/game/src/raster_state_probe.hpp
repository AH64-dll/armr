// The GPU and its real framebuffer are the oracle, not the host's return code.
#pragma once
#include <GLES2/gl2.h>
#include <array>
#include <cstdint>
namespace armr_testgame {
inline void CheckRasterState(void(*check)(const char*,bool)){
 GLint oldfb=0,oldt=0;GLboolean oldmask[4]={};GLfloat clear[4]={};
 glGetIntegerv(GL_FRAMEBUFFER_BINDING,&oldfb);glGetIntegerv(GL_TEXTURE_BINDING_2D,&oldt);
 glGetBooleanv(GL_COLOR_WRITEMASK,oldmask);glGetFloatv(GL_COLOR_CLEAR_VALUE,clear);
 const auto scissor=glIsEnabled(GL_SCISSOR_TEST);if(scissor)glDisable(GL_SCISSOR_TEST);
 GLuint t=0,f=0;glGenTextures(1,&t);glBindTexture(GL_TEXTURE_2D,t);
 glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
 glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,1,1,0,GL_RGBA,GL_UNSIGNED_BYTE,nullptr);
 glGenFramebuffers(1,&f);glBindFramebuffer(GL_FRAMEBUFFER,f);glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,t,0);
 glColorMask(GL_TRUE,GL_TRUE,GL_TRUE,GL_TRUE);glClearColor(.25f,.5f,1,1);glClear(GL_COLOR_BUFFER_BIT);
 std::array<uint8_t,4> a{},b{};glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,a.data());
 check("raster-rust-clear-float-lanes-real-pixel",a==std::array<uint8_t,4>{64,128,255,255}&&glGetError()==GL_NO_ERROR);
 // Invalid enum leaves that state unchanged and must not abort Android.
 glDepthFunc(GL_TEXTURE_2D);bool depth=glGetError()==GL_INVALID_ENUM;
 glStencilFuncSeparate(0xdeadU,GL_ALWAYS,7,0xff);bool stencil=glGetError()==GL_INVALID_ENUM;
 glBlendEquation(0xbeefU);bool blend=glGetError()==GL_INVALID_ENUM;
 check("raster-recoverable-depth-stencil-blend-errors",depth&&stencil&&blend&&glGetError()==GL_NO_ERROR);
 glColorMask(GL_FALSE,GL_TRUE,GL_FALSE,GL_FALSE);glClearColor(1,.25f,0,0);glClear(GL_COLOR_BUFFER_BIT);
 glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,b.data());
 check("raster-mask-after-rejected-state-real-pixel",b==std::array<uint8_t,4>{64,64,255,255}&&glGetError()==GL_NO_ERROR);
 // A zero viewport is valid GL state; it is NOT a request for a fullscreen draw.
 GLint ov[4]={},os[4]={},got[4]={};glGetIntegerv(GL_VIEWPORT,ov);glGetIntegerv(GL_SCISSOR_BOX,os);
 glViewport(4,3,0,0);glGetIntegerv(GL_VIEWPORT,got);check("raster-zero-viewport-not-fullscreen",got[0]==4&&got[1]==3&&got[2]==0&&got[3]==0&&glGetError()==GL_NO_ERROR);
 glViewport(-2,3,0,7);glGetIntegerv(GL_VIEWPORT,got);bool axis=got[0]==-2&&got[1]==3&&got[2]==0&&got[3]==7&&glGetError()==GL_NO_ERROR;
 glViewport(1,2,-1,5);bool bad=glGetError()==GL_INVALID_VALUE;glGetIntegerv(GL_VIEWPORT,got);
 check("raster-one-zero-axis-and-invalid-viewport-retains-box",axis&&bad&&got[0]==-2&&got[1]==3&&got[2]==0&&got[3]==7);
 glColorMask(1,1,1,1);glEnable(GL_SCISSOR_TEST);glScissor(0,0,0,1);glScissor(0,0,1,-1);bool sbad=glGetError()==GL_INVALID_VALUE;
 glClearColor(1,0,0,1);glClear(GL_COLOR_BUFFER_BIT);glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,a.data());glClear(0x2);bool cbad=glGetError()==GL_INVALID_VALUE;
 glLineWidth(-1);bool linebad=glGetError()==GL_INVALID_VALUE;
 check("raster-zero-scissor-and-recoverable-errors",sbad&&cbad&&linebad&&a==b);
 glScissor(0,0,1,1);glClear(GL_COLOR_BUFFER_BIT);glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,a.data());
 check("raster-scissor-crop-works-after-errors",a==std::array<uint8_t,4>{255,0,0,255}&&glGetError()==GL_NO_ERROR);
 glScissor(os[0],os[1],os[2],os[3]);glViewport(ov[0],ov[1],ov[2],ov[3]);if(!scissor) glDisable(GL_SCISSOR_TEST);
 glColorMask(oldmask[0],oldmask[1],oldmask[2],oldmask[3]);glClearColor(clear[0],clear[1],clear[2],clear[3]);if(scissor)glEnable(GL_SCISSOR_TEST);
 glBindFramebuffer(GL_FRAMEBUFFER,oldfb);glBindTexture(GL_TEXTURE_2D,oldt);glDeleteFramebuffers(1,&f);glDeleteTextures(1,&t);
}
}
