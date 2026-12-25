// SPDX-License-Identifier: MIT
// Original AArch64 guest draws a triangle, not a host-side substitute.
#include <stddef.h>
typedef struct ANativeWindow ANativeWindow;
extern int ANativeWindow_setBuffersGeometry(ANativeWindow *,int,int,int);
#include "egl_scene.h"
static GLuint stale_shader;
static GLuint shader(GLenum type,const char *const *src,const GLint *lens,int n){
    GLuint s=glCreateShader(type);GLint yes=0;
    if(s){glShaderSource(s,n,src,lens);glCompileShader(s);glGetShaderiv(s,GL_COMPILE_STATUS,&yes);}
    return yes?s:0;
}
int armr_fixture_cycle(unsigned phase,ANativeWindow *w){
    struct gl_scene g;if(!open_egl(&g,w))return 0;
    static const char *const v[]={"attribute vec2 xy;","void main(){gl_Position=vec4(xy,0.,1.);}"};
    const GLint lengths[]={18,-1};
    const char *frag=phase?"precision mediump float;void main(){gl_FragColor=vec4(0.,1.,0.,1.);}":"precision mediump float;void main(){gl_FragColor=vec4(1.,0.,0.,1.);}";
    const GLfloat coordinates[]={-1.f,-1.f,1.f,-1.f,-1.f,1.f};
    int yes=0;GLuint vs=shader(GL_VERTEX_SHADER,v,lengths,2),fs=shader(GL_FRAGMENT_SHADER,&frag,0,1);
    if(!vs||!fs)goto done;
    if(stale_shader && (glCompileShader(stale_shader),glGetError()!=GL_INVALID_VALUE))goto done;
    stale_shader=vs;
    GLuint pg=glCreateProgram();glAttachShader(pg,vs);glAttachShader(pg,fs);glBindAttribLocation(pg,0,"xy");
    glLinkProgram(pg);GLint ok=0;glGetProgramiv(pg,GL_LINK_STATUS,&ok);if(!ok)goto done;
    glUseProgram(pg);glDeleteShader(vs);glDeleteShader(fs);glDeleteProgram(pg); /* deferred while current/attached */
    GLuint buf=0;glGenBuffers(1,&buf);if(!buf)goto done;
    glVertexAttribPointer(0,2,GL_FLOAT,0,0,(void*)0x40);if(glGetError()!=GL_INVALID_OPERATION)goto done;
    glBindBuffer(GL_ARRAY_BUFFER,buf);glBufferData(GL_ARRAY_BUFFER,sizeof coordinates,coordinates,GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,0,0,NULL);
    glViewport(0,0,16,16);glDisable(GL_DITHER);glDisable(GL_SCISSOR_TEST);glClearColor(0.,0.,0.,1.);glClear(GL_COLOR_BUFFER_BIT);
    glDrawArrays(GL_TRIANGLES,0,4);if(glGetError()!=GL_INVALID_OPERATION)goto done;
#if defined(ARMR_TEST_INDEXED)
    /* Check U8 and little-endian U16 indexed draws in independent guest phases. */
    GLenum type=phase?GL_UNSIGNED_SHORT:GL_UNSIGNED_BYTE;const unsigned ix=phase?2:1;
    GLuint element=0;glGenBuffers(1,&element);
    glDrawElements(GL_TRIANGLES,3,type,(void*)2);if(glGetError()!=GL_INVALID_OPERATION)goto done;
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,element);
    const unsigned char bad8[]={99,0,1,3},good8=2;
    const unsigned short bad16[]={99,0,1,3},good16=2;
    glBufferData(GL_ELEMENT_ARRAY_BUFFER,(GLsizeiptr)(4*ix),phase?(const void*)bad16:(const void*)bad8,GL_STATIC_DRAW);
    glDrawElements(GL_TRIANGLES,3,type,(void*)(size_t)ix);if(glGetError()!=GL_INVALID_OPERATION)goto done;
    glBufferSubData(GL_ELEMENT_ARRAY_BUFFER,4*ix,ix,phase?(const void*)&good16:(const void*)&good8);
    if(glGetError()!=GL_INVALID_VALUE)goto done;
    glBufferSubData(GL_ELEMENT_ARRAY_BUFFER,3*ix,ix,phase?(const void*)&good16:(const void*)&good8);
    glDrawElements(GL_TRIANGLES,3,type,(void*)(size_t)ix);
#else
    glDrawArrays(GL_TRIANGLES,0,3);
#endif
    if(glGetError()!=GL_NO_ERROR||!eglSwapBuffers(g.d,g.s))goto done;
    glDisableVertexAttribArray(0);glDeleteBuffers(1,&buf);glUseProgram(0);yes=glGetError()==GL_NO_ERROR;
done:
    release_egl(&g);return yes;
}
