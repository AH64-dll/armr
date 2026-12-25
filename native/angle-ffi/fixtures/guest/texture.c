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
int armr_fixture_cycle(unsigned phase,ANativeWindow *w){
    /* Resolve against the host's real guest PLT slots before eglInitialize. */
    typedef void (*draw_fn)(GLenum,GLint,GLsizei);
    draw_fn draw=(draw_fn)eglGetProcAddress("glDrawArrays");
    if(!draw||eglGetProcAddress("malloc")||eglGetProcAddress("glUnimplementedARMR")||
       eglGetProcAddress("ANativeWindow_lock"))return 0;
    struct gl_scene g;if(!open_egl(&g,w))return 0;
    static const float verts[]={-1,-1,1,-1,-1,1,1,1};
    /* 3 RGBA texels per row, alignment 8: 4 bytes of padding between rows. */
    static const unsigned char pixels[]={
        255,0,0,255, 0,255,0,255, 0,0,255,255, 35,47,61,73,
        255,255,0,255, 255,0,255,255, 0,255,255,255};
    static const unsigned char white[]={255,255,255,255};
    int yes=0;
    GLuint v=build(GL_VERTEX_SHADER,"attribute vec2 xy;varying vec2 uv;void main(){uv=(xy+1.)*.5;gl_Position=vec4(xy,0.,1.);}");
    GLuint f=build(GL_FRAGMENT_SHADER,"precision mediump float;varying vec2 uv;uniform sampler2D tex;void main(){gl_FragColor=texture2D(tex,uv);}");
    if(!v||!f)goto done;
    GLuint pg=glCreateProgram();glAttachShader(pg,v);glAttachShader(pg,f);glBindAttribLocation(pg,1,"xy");glLinkProgram(pg);
    GLint linked=0;glGetProgramiv(pg,GL_LINK_STATUS,&linked);if(!linked||glGetAttribLocation(pg,"xy")!=1)goto done;
    glUseProgram(pg);GLint location=glGetUniformLocation(pg,"tex");if(location<0||glGetUniformLocation(pg,"missing")!=-1)goto done;
    glUniform1i(location,1);glActiveTexture(GL_TEXTURE1);GLuint tex=0;glGenTextures(1,&tex);if(!tex)goto done;
    if(prior && (glBindTexture(GL_TEXTURE_2D,prior),glGetError()!=GL_INVALID_OPERATION))goto done;
    prior=tex;glBindTexture(GL_TEXTURE_2D,tex);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_EDGE);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_EDGE);
    glPixelStorei(GL_UNPACK_ALIGNMENT,8);glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,3,2,0,GL_RGBA,GL_UNSIGNED_BYTE,pixels);
    glTexSubImage2D(GL_TEXTURE_2D,0,3,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,white);if(glGetError()!=GL_INVALID_VALUE)goto done;
    if(phase)glTexSubImage2D(GL_TEXTURE_2D,0,1,1,1,1,GL_RGBA,GL_UNSIGNED_BYTE,white);
    GLuint b=0;glGenBuffers(1,&b);glBindBuffer(GL_ARRAY_BUFFER,b);glBufferData(GL_ARRAY_BUFFER,sizeof verts,verts,GL_STATIC_DRAW);
    glEnableVertexAttribArray(1);glVertexAttribPointer(1,2,GL_FLOAT,GL_FALSE,0,NULL);
    glViewport(0,0,16,16);glDisable(GL_DITHER);draw(GL_TRIANGLE_STRIP,0,4);
    if(glGetError()!=GL_NO_ERROR||!eglSwapBuffers(g.d,g.s))goto done;
    glDeleteTextures(1,&tex);yes=glGetError()==GL_NO_ERROR;
done:release_egl(&g);return yes;
}
