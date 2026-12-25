// SPDX-License-Identifier: MIT
// Original texture fixture; colors are synthetic data, not imported game assets.
#include <stddef.h>
typedef struct ANativeWindow ANativeWindow;
extern int ANativeWindow_setBuffersGeometry(ANativeWindow *,int,int,int);
#include "egl_scene.h"
static GLuint prior;
static GLuint build(GLenum ty,const char *src){
    GLint valid=0;GLuint h=glCreateShader(ty);glShaderSource(h,1,&src,NULL);glCompileShader(h);glGetShaderiv(h,GL_COMPILE_STATUS,&valid);return valid?h:0;
}
static const unsigned char base[]={    255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,
    255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,
    255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,
    255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,
    255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,
    255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,
    255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,
    255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,255,0,0,};

int armr_fixture_cycle(unsigned phase,ANativeWindow *w){
  struct gl_scene g;if(!open_egl(&g,w))return 0;
  int ok=0;GLuint image=0,buf=0,scratch=0;GLint param=0;GLfloat value=0;
  glGenTextures(1,&image);if(!image||glIsTexture(image)||glIsTexture(0))goto done;
  if(prior){glBindTexture(GL_TEXTURE_2D,prior);if(glGetError()!=GL_INVALID_OPERATION)goto done;}
  prior=image;glBindTexture(GL_TEXTURE_2D,image);if(!glIsTexture(image))goto done;
  glTexParameterf(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,(GLfloat)GL_NEAREST_MIPMAP_NEAREST);
  GLfloat mag=(GLfloat)GL_NEAREST;glTexParameterfv(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,&mag);
  GLint clamp=GL_CLAMP_TO_EDGE;glTexParameteriv(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,&clamp);
  glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_EDGE);
  glGetTexParameterfv(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,&value);if(value!=(GLfloat)GL_NEAREST_MIPMAP_NEAREST)goto done;
  glGetTexParameteriv(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,&param);if(param!=clamp)goto done;
  glPixelStorei(GL_UNPACK_ALIGNMENT,8);
  glTexImage2D(GL_TEXTURE_2D,0,GL_RGB,8,8,0,GL_RGB,GL_UNSIGNED_BYTE,base);
  const unsigned short green[]={0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0,0x07e0};
  unsigned short yellow[]={0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0,0xffe0};
  const unsigned short blue[]={0x001f,0x001f,0,0,0x001f,0x001f};const unsigned short white=0xffff;
  glTexImage2D(GL_TEXTURE_2D,1,GL_RGB,4,4,0,GL_RGB,GL_UNSIGNED_SHORT_5_6_5,green);
  glTexImage2D(GL_TEXTURE_2D,2,GL_RGB,2,2,0,GL_RGB,GL_UNSIGNED_SHORT_5_6_5,blue);
  glTexImage2D(GL_TEXTURE_2D,3,GL_RGB,1,1,0,GL_RGB,GL_UNSIGNED_SHORT_5_6_5,&white);
  glTexSubImage2D(GL_TEXTURE_2D,1,4,0,1,1,GL_RGB,GL_UNSIGNED_SHORT_5_6_5,&white);
  if(glGetError()!=GL_INVALID_VALUE)goto done;
  glTexImage2D(GL_TEXTURE_2D,12,GL_RGB,1,1,0,GL_RGB,GL_UNSIGNED_SHORT_5_6_5,&white);
  if(glGetError()!=GL_INVALID_VALUE)goto done;
  if(phase)glTexSubImage2D(GL_TEXTURE_2D,1,0,0,4,4,GL_RGB,GL_UNSIGNED_SHORT_5_6_5,yellow);
  GLuint v=build(GL_VERTEX_SHADER,"attribute vec2 xy;varying vec2 uv;void main(){uv=(xy+1.)*2.;gl_Position=vec4(xy,0.,1.);}");
  GLuint f=build(GL_FRAGMENT_SHADER,"precision mediump float;varying vec2 uv;uniform sampler2D tex;void main(){gl_FragColor=texture2D(tex,uv);}");
  if(!v||!f)goto done;GLuint pg=glCreateProgram();glAttachShader(pg,v);glAttachShader(pg,f);glBindAttribLocation(pg,1,"xy");glLinkProgram(pg);
  GLint link=0;glGetProgramiv(pg,GL_LINK_STATUS,&link);if(!link)goto done;
  glUseProgram(pg);glUniform1i(glGetUniformLocation(pg,"tex"),0);
  static const float verts[]={-1,-1,1,-1,-1,1,1,1};
  glGenBuffers(1,&buf);glBindBuffer(GL_ARRAY_BUFFER,buf);glBufferData(GL_ARRAY_BUFFER,sizeof verts,verts,GL_STATIC_DRAW);
  glEnableVertexAttribArray(1);glVertexAttribPointer(1,2,GL_FLOAT,GL_FALSE,0,NULL);
  glDisable(GL_DITHER);glViewport(0,0,16,16);
  /* Driver's minification selects mip level 1; explicit guest values must
     survive RGB565 upload and subupdate, not be faked from level zero. */
  glDrawArrays(GL_TRIANGLE_STRIP,0,4);if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
  glGenTextures(1,&scratch);glBindTexture(GL_TEXTURE_2D,scratch);
  glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
  glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
  glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_EDGE);
  glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_EDGE);
  static const unsigned char ones[]={255,255};
  unsigned short packed[]={0xf00f,0x07c1};
  const struct {GLenum fmt,ty;const void *pixels;unsigned char rgba[4];} tests[]={
   {GL_ALPHA,GL_UNSIGNED_BYTE,ones,{0,0,0,255}},
   {GL_LUMINANCE,GL_UNSIGNED_BYTE,ones,{255,255,255,255}},
   {GL_LUMINANCE_ALPHA,GL_UNSIGNED_BYTE,ones,{255,255,255,255}},
   {GL_RGBA,GL_UNSIGNED_SHORT_4_4_4_4,&packed[0],{255,0,0,255}},
   {GL_RGBA,GL_UNSIGNED_SHORT_5_5_5_1,&packed[1],{0,255,0,255}},
  };
  for(unsigned t=0;t<5;t++){
    glTexImage2D(GL_TEXTURE_2D,0,tests[t].fmt,1,1,0,tests[t].fmt,tests[t].ty,tests[t].pixels);
    unsigned char px[4]={0};glDrawArrays(GL_TRIANGLE_STRIP,0,4);glReadPixels(8,8,1,1,GL_RGBA,GL_UNSIGNED_BYTE,px);
    if(glGetError())goto done;
    for(unsigned c=0;c<4;c++)if(px[c]!=tests[t].rgba[c])goto done;
  }
  glDeleteTextures(1,&scratch);if(glIsTexture(scratch))goto done;
  /* Generated mips from level zero replace pre-existing level 1. */
  glBindTexture(GL_TEXTURE_2D,image);glGenerateMipmap(GL_TEXTURE_2D);
  glDrawArrays(GL_TRIANGLE_STRIP,0,4);if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
  ok=1;
 done:release_egl(&g);return ok;
}
