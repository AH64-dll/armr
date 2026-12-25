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

int armr_fixture_cycle(unsigned phase,ANativeWindow *window){
  struct gl_scene g;if(!open_egl(&g,window))return 0;int ok=0;
  const char *vs="attribute vec2 xy;attribute vec4 ink;varying vec4 c;void main(){c=ink;gl_Position=vec4(xy,0.,1.);}";
  const char *fs="precision mediump float;varying vec4 c;void main(){gl_FragColor=c;}";
  GLuint v=build(GL_VERTEX_SHADER,vs),f=build(GL_FRAGMENT_SHADER,fs);if(!v||!f||!glIsShader(v)||glIsShader(0))goto done;
  char code[256];GLsizei len=0;glGetShaderSource(v,256,&len,code);
  unsigned n=0;while(vs[n]){if(n>=256||code[n]!=vs[n])goto done;n++;}
  if(code[n]||(unsigned)len!=n)goto done;
  GLint ranges[3]={0,0,0x12345},precision=0;glGetShaderPrecisionFormat(GL_FRAGMENT_SHADER,GL_MEDIUM_FLOAT,ranges,&precision);
  if(ranges[0]<14||ranges[1]<14||precision<10||ranges[2]!=0x12345)goto done;
  GLuint pg=glCreateProgram();if(!pg||!glIsProgram(pg)||glIsProgram(0))goto done;
  glAttachShader(pg,v);glAttachShader(pg,f);glBindAttribLocation(pg,0,"xy");glBindAttribLocation(pg,1,"ink");glLinkProgram(pg);glUseProgram(pg);glValidateProgram(pg);
  GLint value=0;glGetProgramiv(pg,GL_VALIDATE_STATUS,&value);if(!value)goto done;glReleaseShaderCompiler();
  GLuint b=0;glGenBuffers(1,&b);if(glIsBuffer(b)||glIsBuffer(0))goto done;
  if(prior){glBindBuffer(GL_ARRAY_BUFFER,prior);if(glGetError()!=GL_INVALID_OPERATION)goto done;}
  prior=b;glBindBuffer(GL_ARRAY_BUFFER,b);if(!glIsBuffer(b))goto done;
  static const short vertices[]={0,0, -32767,-32767, 32767,-32767,-32767,32767,32767,32767};
  glBufferData(GL_ARRAY_BUFFER,sizeof vertices,vertices,GL_STATIC_DRAW);
  glGetBufferParameteriv(GL_ARRAY_BUFFER,GL_BUFFER_SIZE,&value);if(value!=sizeof vertices)goto done;
  glGetBufferParameteriv(GL_ARRAY_BUFFER,GL_BUFFER_USAGE,&value);if(value!=GL_STATIC_DRAW)goto done;
  glVertexAttribPointer(0,2,GL_SHORT,GL_TRUE,0,(void*)4);glEnableVertexAttribArray(0);glDisableVertexAttribArray(1);
  void *ptr=0;glGetVertexAttribPointerv(0,GL_VERTEX_ATTRIB_ARRAY_POINTER,&ptr);if(ptr!=(void*)4)goto done;
  GLfloat a[5]={0,0,0,0,99};glGetVertexAttribfv(0,GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING,a);
  if(a[0]!=(GLfloat)b||a[1]!=0||a[4]!=99)goto done;
  glGetVertexAttribfv(0,GL_VERTEX_ATTRIB_ARRAY_TYPE,a);if(a[0]!=(GLfloat)GL_SHORT)goto done;
  glGetVertexAttribfv(0,GL_VERTEX_ATTRIB_ARRAY_NORMALIZED,a);if(a[0]!=1)goto done;
  glVertexAttrib1f(1,.125);glGetVertexAttribfv(1,GL_CURRENT_VERTEX_ATTRIB,a);if(a[0]!=.125||a[1]!=0||a[2]!=0||a[3]!=1||a[4]!=99)goto done;
  glVertexAttrib2f(1,.25,.5);glGetVertexAttribfv(1,GL_CURRENT_VERTEX_ATTRIB,a);if(a[0]!=.25||a[1]!=.5||a[2]!=0||a[3]!=1)goto done;
  glVertexAttrib3f(1,0,.25,.5);glGetVertexAttribfv(1,GL_CURRENT_VERTEX_ATTRIB,a);if(a[2]!=.5||a[3]!=1)goto done;
  const GLfloat vals[]={.25,.5,.75,1};
  glVertexAttrib1fv(1,vals);glVertexAttrib2fv(1,vals);glVertexAttrib3fv(1,vals);
  glGetVertexAttribfv(1,GL_CURRENT_VERTEX_ATTRIB,a);if(a[0]!=.25||a[1]!=.5||a[2]!=.75||a[3]!=1)goto done;
  GLfloat color[]={phase?0.f:1.f,0,phase?1.f:0.f,1};
  if(phase)glVertexAttrib4fv(1,color);else glVertexAttrib4f(1,color[0],color[1],color[2],color[3]);
  glGetVertexAttribfv(1,GL_CURRENT_VERTEX_ATTRIB,a);for(unsigned i=0;i<4;i++)if(a[i]!=color[i])goto done;
  glDisable(GL_DITHER);glEnable(GL_BLEND);if(glIsEnabled(GL_DITHER)||!glIsEnabled(GL_BLEND))goto done;
  glBlendFuncSeparate(GL_ONE,GL_ZERO,GL_ZERO,GL_ONE);glGetIntegerv(GL_BLEND_SRC_RGB,&value);if(value!=GL_ONE)goto done;
  glGetIntegerv(GL_BLEND_SRC_ALPHA,&value);if(value!=GL_ZERO)goto done;
  glDisable(GL_BLEND);glDisable(GL_SCISSOR_TEST);glViewport(0,0,16,16);glDrawArrays(GL_TRIANGLE_STRIP,0,4);
  if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
  glDeleteBuffers(1,&b);if(glIsBuffer(b)||glGetError())goto done;ok=1;
 done:release_egl(&g);return ok;
}
