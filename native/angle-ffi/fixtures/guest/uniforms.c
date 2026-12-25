// SPDX-License-Identifier: MIT
// Original shader transform and typed uniforms; not third-party game material.
#include <stddef.h>
typedef struct ANativeWindow ANativeWindow;
extern int ANativeWindow_setBuffersGeometry(ANativeWindow*,int,int,int);
#include "egl_scene.h"
static const GLubyte *skip_exact(const GLubyte *p,const char *n){
    while(*n&&*p==(GLubyte)*n){p++;n++;}
    if(*n||(*p&&*p!=' '))return 0;
    return *p==' '?p+1:p;
}
static int curated(const GLubyte *p){
    const char *etc="GL_OES_compressed_ETC1_RGB8_texture",*vao="GL_OES_vertex_array_object",*inst="GL_ANGLE_instanced_arrays";
    GLint count=0,formats[2]={0,123};glGetIntegerv(GL_NUM_COMPRESSED_TEXTURE_FORMATS,&count);glGetIntegerv(GL_COMPRESSED_TEXTURE_FORMATS,formats);
    if(!p||count<0||count>1||formats[1]!=123)return 0;
    if(count){if(formats[0]!=0x8d64||(p=skip_exact(p,etc))==0)return 0;}else if(formats[0]!=0)return 0;
    if(!*p)return 1;
    const GLubyte *next=skip_exact(p,vao);
    if(next){GLint binding=-1;glGetIntegerv(0x85b5,&binding);if(binding||glGetError())return 0;p=next;}
    if(!*p)return 1;
    if((p=skip_exact(p,inst))==0||*p)return 0;
    GLfloat divisor=-1;glGetVertexAttribfv(0,0x88fe,&divisor);
    return divisor==0&&glGetError()==GL_NO_ERROR;
}
static GLuint compile(GLenum ty,const char *src){
    GLint ok=0;GLuint h=glCreateShader(ty);glShaderSource(h,1,&src,NULL);glCompileShader(h);glGetShaderiv(h,GL_COMPILE_STATUS,&ok);return ok?h:0;
}
int armr_fixture_cycle(unsigned phase,ANativeWindow *w){
    struct gl_scene g;if(!open_egl(&g,w))return 0;
    const GLubyte *vendor=glGetString(GL_VENDOR),*renderer=glGetString(GL_RENDERER),*version=glGetString(GL_VERSION),*ext=glGetString(GL_EXTENSIONS);
    if(!vendor||!vendor[0]||!renderer||!renderer[0]||!version||version[10]!='2'||!curated(ext)||glGetString(GL_RENDERER)!=renderer)goto early;
    if(glGetString(0xdeadbeef)!=NULL||glGetError()!=GL_INVALID_ENUM)goto early;
    const GLfloat xy[]={-1,-1,1,-1,-1,1,1,1};
    GLfloat matrix[]={.5f,0,0,0, 0,1,0,0, 0,0,1,0, phase?.5f:-.5f,0,0,1};
    const GLint flags[]={0,1};const GLfloat bias[]={0,0,phase?1.f:0.f,0};
    int yes=0;
    const GLchar *not_a_shader="this intentionally has no valid shader main function";
    GLuint broken=glCreateShader(GL_VERTEX_SHADER);glShaderSource(broken,1,&not_a_shader,NULL);glCompileShader(broken);
    GLint valid=1;glGetShaderiv(broken,GL_COMPILE_STATUS,&valid);if(valid!=0)goto done;
    GLchar log[10]={0};log[8]='!';GLsizei written=-1;glGetShaderInfoLog(broken,8,&written,log);
    if(written<=0||written>7||log[written]!=0||log[8]!='!')goto done;glDeleteShader(broken);
    GLuint v=compile(GL_VERTEX_SHADER,"attribute vec2 xy;uniform mat4 m;void main(){gl_Position=m*vec4(xy,0.,1.);}");
    GLuint f=compile(GL_FRAGMENT_SHADER,"precision mediump float;uniform vec4 tint;uniform ivec2 chan;uniform vec4 bias;void main(){gl_FragColor=vec4(tint.r*float(chan.x),tint.g*float(chan.y),bias.b,1.);}");
    if(!v||!f)goto done;
    GLuint p=glCreateProgram();glAttachShader(p,v);glAttachShader(p,f);glBindAttribLocation(p,0,"xy");glLinkProgram(p);
    GLint ok=0;glGetProgramiv(p,GL_LINK_STATUS,&ok);if(!ok)goto done;glUseProgram(p);
    GLint virtual_pg=0,max_tex=0;glGetIntegerv(GL_CURRENT_PROGRAM,&virtual_pg);
    glGetIntegerv(GL_MAX_TEXTURE_SIZE,&max_tex);if((GLuint)virtual_pg!=p||max_tex<=0||max_tex>2048)goto done;
    GLint lm=glGetUniformLocation(p,"m"),lc=glGetUniformLocation(p,"chan"),lt=glGetUniformLocation(p,"tint"),lb=glGetUniformLocation(p,"bias");
    if(lm<0||lc<0||lt<0||lb<0)goto done;
    glUniformMatrix4fv(lm,1,GL_TRUE,matrix);if(glGetError()!=GL_INVALID_VALUE)goto done;
    glUniformMatrix4fv(lm,1,GL_FALSE,matrix);glUniform4fv(lb,1,bias);
    glUniform4f(lt,phase?.125f:1.f,phase?1.f:.5f,0,1);if(phase)glUniform2iv(lc,1,flags);else glUniform2i(lc,1,0);
    glUniform4fv(-1,1,NULL);if(glGetError()!=GL_NO_ERROR)goto done;
    GLuint b=0;glGenBuffers(1,&b);glBindBuffer(GL_ARRAY_BUFFER,b);glBufferData(GL_ARRAY_BUFFER,sizeof xy,xy,GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,0,0,NULL);glViewport(0,0,16,16);glDisable(GL_DITHER);
    GLint view[5]={0,0,0,0,12345};glGetIntegerv(GL_VIEWPORT,view);if(view[0]||view[1]||view[2]!=16||view[3]!=16||view[4]!=12345)goto done;
    GLfloat range[3]={0,0,47};glDepthRangef(.25f,.75f);glGetFloatv(GL_DEPTH_RANGE,range);if(range[0]!=.25f||range[1]!=.75f||range[2]!=47.f)goto done;
    GLboolean masks[5]={0,0,0,0,77};glGetBooleanv(GL_COLOR_WRITEMASK,masks);if(!masks[0]||!masks[1]||!masks[2]||!masks[3]||masks[4]!=77)goto done;
    glGetIntegerv(0xdeadbeef,view+4);if(glGetError()!=GL_INVALID_ENUM||view[4]!=12345)goto done;
    glClearColor(0,0,0,1);glClear(GL_COLOR_BUFFER_BIT);glDrawArrays(GL_TRIANGLE_STRIP,0,4);
    yes=glGetError()==GL_NO_ERROR&&eglSwapBuffers(g.d,g.s);
done:release_egl(&g);return yes;
early:release_egl(&g);return 0;
}
