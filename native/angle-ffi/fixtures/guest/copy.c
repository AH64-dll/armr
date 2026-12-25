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

static void params(void){
  glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
  glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_EDGE);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_EDGE);
}
int armr_fixture_cycle(unsigned phase,ANativeWindow *window){
  struct gl_scene g;if(!open_egl(&g,window))return 0;
  int ok=0;GLuint dest=0,src=0,fb=0,buf=0;
  glDisable(GL_DITHER);glDisable(GL_SCISSOR_TEST);
  glClearColor(1,0,0,1);glClear(GL_COLOR_BUFFER_BIT);glEnable(GL_SCISSOR_TEST);glScissor(8,0,8,16);
  glClearColor(0,1,0,1);glClear(GL_COLOR_BUFFER_BIT);glDisable(GL_SCISSOR_TEST);
  glGenTextures(1,&dest);glBindTexture(GL_TEXTURE_2D,dest);params();
  if(prior){glBindTexture(GL_TEXTURE_2D,prior);if(glGetError()!=GL_INVALID_OPERATION)goto done;}
  prior=dest;glCopyTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,0,0,4,4,0);
  glCopyTexSubImage2D(GL_TEXTURE_2D,0,2,0,8,0,2,4);
  glCopyTexSubImage2D(GL_TEXTURE_2D,0,0,0,16,0,1,1);if(glGetError()!=GL_INVALID_VALUE)goto done;
  glGenTextures(1,&src);glBindTexture(GL_TEXTURE_2D,src);params();
  glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,4,4,0,GL_RGBA,GL_UNSIGNED_BYTE,0);
  glGenFramebuffers(1,&fb);glBindFramebuffer(GL_FRAMEBUFFER,fb);
  glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,src,0);
  if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE)goto done;
  glClearColor(phase?1:0,phase?1:0,phase?0:1,1);glClear(GL_COLOR_BUFFER_BIT);
  glCopyTexSubImage2D(GL_TEXTURE_2D,0,0,0,0,0,1,1);if(glGetError()!=GL_INVALID_OPERATION)goto done;
  glBindTexture(GL_TEXTURE_2D,dest);
  glCopyTexSubImage2D(GL_TEXTURE_2D,0,0,2,0,0,2,2);
  if(glGetError())goto done;glBindFramebuffer(GL_FRAMEBUFFER,0);
  GLuint v=build(GL_VERTEX_SHADER,"attribute vec2 xy;varying vec2 uv;void main(){uv=(xy+1.)*.5;gl_Position=vec4(xy,0.,1.);}");
  GLuint f=build(GL_FRAGMENT_SHADER,"precision mediump float;varying vec2 uv;uniform sampler2D tex;void main(){gl_FragColor=texture2D(tex,uv);}");
  if(!v||!f)goto done;GLuint pg=glCreateProgram();glAttachShader(pg,v);glAttachShader(pg,f);glBindAttribLocation(pg,1,"xy");glLinkProgram(pg);glUseProgram(pg);
  GLint link=0;glGetProgramiv(pg,GL_LINK_STATUS,&link);if(!link)goto done;
  glUniform1i(glGetUniformLocation(pg,"tex"),0);
  static const float verts[]={-1,-1,1,-1,-1,1,1,1};
  glGenBuffers(1,&buf);glBindBuffer(GL_ARRAY_BUFFER,buf);glBufferData(GL_ARRAY_BUFFER,sizeof verts,verts,GL_STATIC_DRAW);
  glEnableVertexAttribArray(1);glVertexAttribPointer(1,2,GL_FLOAT,GL_FALSE,0,0);
  glViewport(0,0,16,16);glDrawArrays(GL_TRIANGLE_STRIP,0,4);if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
  GLint count=0,fmt[2]={0,0x7a5a};
  glGetIntegerv(GL_NUM_COMPRESSED_TEXTURE_FORMATS,&count);glGetIntegerv(GL_COMPRESSED_TEXTURE_FORMATS,fmt);
  if(count!=1||fmt[0]!=0x8d64||fmt[1]!=0x7a5a||!glGetString(GL_EXTENSIONS)[0])goto done;
  /* ETC1 individual mode, identical 4-bit base colors per subblock,
     codeword table zero, pixel selector zero (+2). No external pixels. */
  const unsigned char rg[]={0xff,0,0,0,0,0,0,0, 0,0xff,0,0,0,0,0,0};
  const unsigned char by[]={0,0,0xff,0,0,0,0,0, 0xff,0xff,0,0,0,0,0,0};
  glCompressedTexImage2D(GL_TEXTURE_2D,0,0x8d64,8,4,0,15,rg);if(glGetError()!=GL_INVALID_VALUE)goto done;
  glCompressedTexImage2D(GL_TEXTURE_2D,0,0x8d64,8,4,0,16,phase?by:rg);
  glCompressedTexSubImage2D(GL_TEXTURE_2D,0,0,0,4,4,0x8d64,8,rg);if(glGetError()!=GL_INVALID_OPERATION)goto done;
  glDrawArrays(GL_TRIANGLE_STRIP,0,4);if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
  ok=1;
 done:release_egl(&g);return ok;
}
