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
    glPixelStorei(GL_PACK_ALIGNMENT,8);unsigned char readback[32];for(unsigned i=0;i<32;i++)readback[i]=0x5a;
    glReadPixels(16,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,readback);if(glGetError()!=GL_INVALID_VALUE||readback[0]!=0x5a)goto done;
    glReadPixels(4,7,3,2,GL_RGBA,GL_UNSIGNED_BYTE,readback);
    const unsigned char row0[]={255,0,0,255, 0,255,0,255, 0,255,0,255};
    unsigned char row1[]={255,255,0,255, 255,0,255,255, 255,0,255,255};if(phase){row1[5]=row1[9]=255;}
    for(unsigned i=0;i<12;i++){if(readback[i]!=row0[i]||readback[16+i]!=row1[i])goto done;}
    for(unsigned i=0;i<4;i++){if(readback[12+i]!=0x5a||readback[28+i]!=0x5a)goto done;}
    GLint pack=0;glGetIntegerv(GL_PACK_ALIGNMENT,&pack);if(pack!=8)goto done;
    if(glGetError()!=GL_NO_ERROR||!eglSwapBuffers(g.d,g.s))goto done;
    glDeleteTextures(1,&tex);yes=glGetError()==GL_NO_ERROR;
done:release_egl(&g);return yes;
}
