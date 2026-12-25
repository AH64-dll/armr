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

static int eq(const char *a,const char *b){while(*a&&*a==*b){a++;b++;}return *a==*b;}
int armr_fixture_cycle(unsigned phase,ANativeWindow *window){
  struct gl_scene g;if(!open_egl(&g,window))return 0;int ok=0;
  GLuint v=build(GL_VERTEX_SHADER,"attribute vec2 xy;uniform mat2 basis;uniform vec4 offsets[2];void main(){gl_Position=vec4(basis*xy,0.,1.)+offsets[0]+offsets[1];}");
  GLuint f=build(GL_FRAGMENT_SHADER,"precision mediump float;uniform vec3 ink;uniform int mode;void main(){gl_FragColor=vec4(mode==1?ink:ink.bgr,1.);}");
  if(!v||!f)goto done;
  GLuint pg=glCreateProgram();glAttachShader(pg,v);glAttachShader(pg,f);glBindAttribLocation(pg,0,"xy");glLinkProgram(pg);glUseProgram(pg);
  GLint linked=0;glGetProgramiv(pg,GL_LINK_STATUS,&linked);if(!linked)goto done;
  if(prior){GLuint x=0;GLsizei l=0;glGetAttachedShaders(prior,1,&l,&x);if(glGetError()!=GL_INVALID_VALUE)goto done;}
  prior=pg;
  GLuint names[3]={0,0,0x123456};GLsizei n=0;
  glGetAttachedShaders(pg,3,&n,names);
  if(n!=2||names[2]!=0x123456||!((names[0]==v&&names[1]==f)||(names[0]==f&&names[1]==v)))goto done;
  glDeleteShader(v);glDeleteShader(f);n=0;glGetAttachedShaders(pg,1,&n,names);if(n!=1||(names[0]!=v&&names[0]!=f))goto done;
  char name[32]; GLint count=0; GLenum type=0;
  glGetActiveAttrib(pg,0,32,&n,&count,&type,name);if(n!=2||count!=1||type!=GL_FLOAT_VEC2||!eq(name,"xy"))goto done;
  char tiny[3]={99,99,99};glGetActiveAttrib(pg,0,2,&n,&count,&type,tiny);
  if(n!=1||tiny[0]!='x'||tiny[1]!=0||tiny[2]!=99)goto done;
  glGetActiveAttrib(pg,0,0,&n,&count,&type,0);if(n!=0||count!=1||type!=GL_FLOAT_VEC2)goto done;
  GLint active=0;glGetProgramiv(pg,GL_ACTIVE_UNIFORMS,&active);if(active!=4)goto done;
  int matched=0;
  for(GLuint i=0;i<(GLuint)active;i++){
      glGetActiveUniform(pg,i,32,&n,&count,&type,name);
      if(eq(name,"basis")&&type==GL_FLOAT_MAT2&&count==1)matched|=1;
      if(eq(name,"offsets[0]")&&type==GL_FLOAT_VEC4&&count==2)matched|=2;
      if(eq(name,"ink")&&type==GL_FLOAT_VEC3&&count==1)matched|=4;
      if(eq(name,"mode")&&type==GL_INT&&count==1)matched|=8;
  }
  if(matched!=15)goto done;
  name[0]='!';glGetActiveUniform(pg,active,32,&n,&count,&type,name);
  if(glGetError()!=GL_INVALID_VALUE||name[0]!='!')goto done;
  GLint basis=glGetUniformLocation(pg,"basis"),offset0=glGetUniformLocation(pg,"offsets[0]"),offset1=glGetUniformLocation(pg,"offsets[1]");
  GLint ink=glGetUniformLocation(pg,"ink"),mode=glGetUniformLocation(pg,"mode");
  if(basis<0||offset0<0||offset1<0||ink<0||mode<0)goto done;
  static const GLfloat matrix[]={1,0,0,1},offsets[]={.25,.25,0,0,-.25,-.25,0,0};
  glUniformMatrix2fv(basis,1,GL_FALSE,matrix);glUniform4fv(offset0,2,offsets);
  glUniform3f(ink,1,0,0);glUniform1i(mode,phase?2:1);
  GLfloat m[5]={0,0,0,0,123};
  glGetUniformfv(pg,basis,m);if(m[4]!=123)goto done;for(unsigned i=0;i<4;i++)if(m[i]!=matrix[i])goto done;
  glGetUniformfv(pg,offset1,m);if(m[4]!=123)goto done;for(unsigned i=0;i<4;i++)if(m[i]!=offsets[4+i])goto done;
  m[3]=123;glGetUniformfv(pg,ink,m);if(m[0]!=1||m[1]||m[2]||m[3]!=123)goto done;
  GLint iv[]={0,77};glGetUniformiv(pg,mode,iv);if(iv[0]!=(phase?2:1)||iv[1]!=77)goto done;
  iv[0]=99;glGetUniformiv(pg,-1,iv);if(glGetError()!=GL_INVALID_OPERATION||iv[0]!=99)goto done;
  static const float verts[]={-1,-1,1,-1,-1,1,1,1};GLuint b=0;
  glGenBuffers(1,&b);glBindBuffer(GL_ARRAY_BUFFER,b);glBufferData(GL_ARRAY_BUFFER,sizeof verts,verts,GL_STATIC_DRAW);
  glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,NULL);glDisable(GL_DITHER);glViewport(0,0,16,16);
  glDrawArrays(GL_TRIANGLE_STRIP,0,4);if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
  ok=1;
 done:release_egl(&g);return ok;
}
