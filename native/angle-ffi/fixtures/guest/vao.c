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

extern void glGenVertexArrays(GLsizei,GLuint*);
extern void glBindVertexArray(GLuint);
extern void glDeleteVertexArrays(GLsizei,const GLuint*);
extern GLboolean glIsVertexArray(GLuint);
extern void glGenVertexArraysOES(GLsizei,GLuint*);
extern void glBindVertexArrayOES(GLuint);
extern void glDeleteVertexArraysOES(GLsizei,const GLuint*);
extern GLboolean glIsVertexArrayOES(GLuint);
extern void glGenVertexArraysEXT(GLsizei,GLuint*);
extern void glBindVertexArrayEXT(GLuint);
extern void glDeleteVertexArraysEXT(GLsizei,const GLuint*);
extern GLboolean glIsVertexArrayEXT(GLuint);
int armr_fixture_cycle(unsigned phase,ANativeWindow *window){
  struct gl_scene g;if(!open_egl(&g,window))return 0;
  int yes=0;
  GLuint va[2]={0},buffers[4]={0},new_buffer=0;GLint value=0;
  if(phase)glGenVertexArrays(2,va);else glGenVertexArraysOES(2,va);
  if(!va[0]||!va[1]||va[0]==va[1]||glIsVertexArrayOES(va[0]))goto done;
  if(prior){glBindVertexArrayOES(prior);if(glGetError()!=GL_INVALID_OPERATION)goto done;}
  prior=va[0];glGenBuffers(4,buffers);
  static const float left[]={-1,-1,0,-1,-1,1,0,1},right[]={0,-1,1,-1,0,1,1,1};
  static const unsigned char index[]={0,1,2,3};
  for(unsigned i=0;i<2;i++){
    if(i)glBindVertexArrayEXT(va[i]);else glBindVertexArrayOES(va[i]);
    if(!glIsVertexArrayEXT(va[i]))goto done;
    glBindBuffer(GL_ARRAY_BUFFER,buffers[i*2]);glBufferData(GL_ARRAY_BUFFER,sizeof left,i?right:left,GL_STATIC_DRAW);
    glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,0);glEnableVertexAttribArray(0);
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,buffers[i*2+1]);glBufferData(GL_ELEMENT_ARRAY_BUFFER,sizeof index,index,GL_STATIC_DRAW);
    glGetIntegerv(0x85b5,&value);if((GLuint)value!=va[i])goto done;
  }
  /* Driver retains buffers referenced by the inactive VAO. Old guest names
     are retired, but its authoritative index/vertex storage is still needed. */
  glDeleteBuffers(2,buffers);
  if(glIsBuffer(buffers[0])||glIsBuffer(buffers[1]))goto done;
  glBindBuffer(GL_ARRAY_BUFFER,buffers[0]);if(glGetError()!=GL_INVALID_OPERATION)goto done;
  glGenBuffers(1,&new_buffer);if(new_buffer==buffers[0]||new_buffer==buffers[1])goto done;
  glBindBuffer(GL_ARRAY_BUFFER,new_buffer);glBufferData(GL_ARRAY_BUFFER,sizeof right,right,GL_STATIC_DRAW);
  GLuint v=build(GL_VERTEX_SHADER,"attribute vec2 xy;void main(){gl_Position=vec4(xy,0.,1.);}");
  GLuint f=build(GL_FRAGMENT_SHADER,"precision mediump float;uniform vec3 color;void main(){gl_FragColor=vec4(color,1.);}");
  if(!v||!f)goto done;GLuint pg=glCreateProgram();glAttachShader(pg,v);glAttachShader(pg,f);glBindAttribLocation(pg,0,"xy");glLinkProgram(pg);glUseProgram(pg);
  GLint link=0;glGetProgramiv(pg,GL_LINK_STATUS,&link);if(!link)goto done;GLint tint=glGetUniformLocation(pg,"color");
  glDisable(GL_DITHER);glClearColor(0,0,0,1);glClear(GL_COLOR_BUFFER_BIT);glViewport(0,0,16,16);
  glBindVertexArray(va[0]);
  glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&value);if((GLuint)value!=new_buffer)goto done;
  glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING,&value);if((GLuint)value!=buffers[1])goto done;
  GLfloat bound=0;glGetVertexAttribfv(0,GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING,&bound);if(bound!=(GLfloat)buffers[0])goto done;
  glUniform3f(tint,phase?0:1,0,phase?1:0);glDrawElements(GL_TRIANGLE_STRIP,4,GL_UNSIGNED_BYTE,0);
  glBindVertexArrayEXT(va[1]);glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING,&value);if((GLuint)value!=buffers[3])goto done;
  glUniform3f(tint,phase?1:0,1,0);glDrawElements(GL_TRIANGLE_STRIP,4,GL_UNSIGNED_BYTE,0);
  if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
  glDeleteVertexArraysOES(1,&va[1]);glGetIntegerv(0x85b5,&value);if(value||glIsVertexArray(va[1]))goto done;
  glBindVertexArrayEXT(va[1]);if(glGetError()!=GL_INVALID_OPERATION)goto done;
  glDeleteVertexArraysEXT(1,&va[0]);if(glIsVertexArrayOES(va[0])||glGetError()!=GL_NO_ERROR)goto done;
  yes=1;
 done:release_egl(&g);return yes;
}
