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
    struct gl_scene g;if(!open_egl(&g,w))return 0;
    int ok=0; GLuint fb[2]={0},tex=0,buf=0; GLint bound=0;
    glDisable(GL_DITHER);glDisable(GL_SCISSOR_TEST);glViewport(0,0,16,16);
    glClearColor(0,0,1,1);glClear(GL_COLOR_BUFFER_BIT);
    glGenFramebuffers(2,fb);
    if(!fb[0]||!fb[1]||fb[0]==fb[1]||glIsFramebuffer(fb[0])||glIsFramebuffer(0))goto done;
    if(prior){glBindFramebuffer(GL_FRAMEBUFFER,prior);if(glGetError()!=GL_INVALID_OPERATION)goto done;}
    prior=fb[0];
    glBindFramebuffer(GL_FRAMEBUFFER,fb[0]);if(!glIsFramebuffer(fb[0]))goto done;
    unsigned char sample[4]={25,87,90,99};
    if(glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE)goto done;
    glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);
    if(glGetError()!=GL_INVALID_FRAMEBUFFER_OPERATION||sample[0]!=25)goto done;
    glGenTextures(1,&tex);glBindTexture(GL_TEXTURE_2D,tex);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_EDGE);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_EDGE);
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,4,4,0,GL_RGBA,GL_UNSIGNED_BYTE,NULL);
    glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,tex,0);
    if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE)goto done;
    glViewport(0,0,4,4);glClearColor(phase?0:1,phase?1:0,0,1);glClear(GL_COLOR_BUFFER_BIT);
    /* Only a real shader draw may make the white upper-right patch. */
    GLuint v=build(GL_VERTEX_SHADER,"attribute vec2 xy;varying vec2 uv;void main(){uv=(xy+1.)*.5;gl_Position=vec4(xy,0.,1.);}");
    GLuint solid=build(GL_FRAGMENT_SHADER,"precision mediump float;void main(){gl_FragColor=vec4(1.);}");
    GLuint solidpg=glCreateProgram();glAttachShader(solidpg,v);glAttachShader(solidpg,solid);
    glBindAttribLocation(solidpg,1,"xy");glLinkProgram(solidpg);GLint good=0;
    glGetProgramiv(solidpg,GL_LINK_STATUS,&good);if(!solid||!v||!good)goto done;
    glUseProgram(solidpg);static const float verts[]={-1,-1,1,-1,-1,1,1,1};
    glGenBuffers(1,&buf);glBindBuffer(GL_ARRAY_BUFFER,buf);glBufferData(GL_ARRAY_BUFFER,sizeof verts,verts,GL_STATIC_DRAW);
    glEnableVertexAttribArray(1);glVertexAttribPointer(1,2,GL_FLOAT,GL_FALSE,0,NULL);
    GLuint ds[2]={0};glGenRenderbuffers(2,ds);
    if(!ds[0]||!ds[1]||glIsRenderbuffer(ds[0])||glIsRenderbuffer(0))goto done;
    /* Negative and positive *fragment* controls against actual depth/stencil
       storage. A missing or ignored attachment changes pixels and fails. */
    const GLenum attachments[2]={GL_DEPTH_ATTACHMENT,GL_STENCIL_ATTACHMENT};
    for(unsigned k=0;k<2;k++){
       GLenum target=attachments[k],fmt=k?GL_STENCIL_INDEX8:GL_DEPTH_COMPONENT16;
       glBindRenderbuffer(GL_RENDERBUFFER,ds[k]);if(!glIsRenderbuffer(ds[k]))goto done;
       glRenderbufferStorage(GL_RENDERBUFFER,fmt,2049,4);if(glGetError()!=GL_INVALID_VALUE)goto done;
       glRenderbufferStorage(GL_RENDERBUFFER,fmt,4,4);
       GLint got=0;glGetRenderbufferParameteriv(GL_RENDERBUFFER,GL_RENDERBUFFER_WIDTH,&got);if(got!=4)goto done;
       glGetIntegerv(GL_RENDERBUFFER_BINDING,&got);if((GLuint)got!=ds[k])goto done;
       glFramebufferRenderbuffer(GL_FRAMEBUFFER,target,GL_RENDERBUFFER,ds[k]);
       if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE)goto done;
       glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER,target,GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME,&got);if((GLuint)got!=ds[k])goto done;
       glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER,target,GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE,&got);if(got!=GL_RENDERBUFFER)goto done;
       glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME,&got);if((GLuint)got!=tex)goto done;
       glClearColor(phase?0:1,phase?1:0,0,1);glClear(GL_COLOR_BUFFER_BIT);
       if(!k){glEnable(GL_DEPTH_TEST);glDepthMask(GL_TRUE);glClearDepthf(0);glClear(GL_DEPTH_BUFFER_BIT);glDepthFunc(GL_LESS);}
       else {glEnable(GL_STENCIL_TEST);glStencilMask(255);glClearStencil(0);glClear(GL_STENCIL_BUFFER_BIT);glStencilFunc(GL_EQUAL,1,255);glStencilOp(GL_KEEP,GL_KEEP,GL_KEEP);}
       glDrawArrays(GL_TRIANGLE_STRIP,0,4);
       glReadPixels(3,3,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);if(sample[2]!=0)goto done;
       if(!k){glClearDepthf(1);glClear(GL_DEPTH_BUFFER_BIT);}else{glClearStencil(1);glClear(GL_STENCIL_BUFFER_BIT);}
       glEnable(GL_SCISSOR_TEST);glScissor(2,2,2,2);glDrawArrays(GL_TRIANGLE_STRIP,0,4);glDisable(GL_SCISSOR_TEST);
       glReadPixels(3,3,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);if(sample[0]!=255||sample[1]!=255||sample[2]!=255)goto done;
       glDisable(k?GL_STENCIL_TEST:GL_DEPTH_TEST);
       glDeleteRenderbuffers(1,&ds[k]);glGetIntegerv(GL_RENDERBUFFER_BINDING,&got);if(got!=0||glIsRenderbuffer(ds[k]))goto done;
       glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER,target,GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE,&got);if(got!=GL_NONE)goto done;
    }
    sample[0]=25;
    /* Changing the attachment changes the real pixels and allowed crop extent. */
    GLuint alternate=0;glGenTextures(1,&alternate);glBindTexture(GL_TEXTURE_2D,alternate);
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,2,1,0,GL_RGBA,GL_UNSIGNED_BYTE,NULL);
    glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,alternate,0);
    glClearColor(1,0,1,1);glClear(GL_COLOR_BUFFER_BIT);
    glReadPixels(2,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);if(glGetError()!=GL_INVALID_VALUE||sample[0]!=25)goto done;
    glReadPixels(1,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);if(sample[0]!=255||sample[1]||sample[2]!=255||sample[3]!=255)goto done;
    glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,tex,0);glDeleteTextures(1,&alternate);glBindTexture(GL_TEXTURE_2D,tex);
    sample[0]=25;
    glReadPixels(4,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);if(glGetError()!=GL_INVALID_VALUE||sample[0]!=25)goto done;
    glReadPixels(3,3,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);
    for(int i=0;i<4;i++)if(sample[i]!=255)goto done;
    /* EGL displays the blue window, not the FBO under the guest's brush. */
    if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
    glGetIntegerv(GL_FRAMEBUFFER_BINDING,&bound);if((GLuint)bound!=fb[0])goto done;
    glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);
    if(sample[0]!=(phase?0:255)||sample[1]!=(phase?255:0)||sample[2]!=0||sample[3]!=255)goto done;
    glBindFramebuffer(GL_FRAMEBUFFER,0);
    GLuint f=build(GL_FRAGMENT_SHADER,"precision mediump float;varying vec2 uv;uniform sampler2D tex;void main(){gl_FragColor=texture2D(tex,uv);}");
    GLuint pg=glCreateProgram();glAttachShader(pg,v);glAttachShader(pg,f);glBindAttribLocation(pg,1,"xy");glLinkProgram(pg);
    good=0;glGetProgramiv(pg,GL_LINK_STATUS,&good);if(!v||!f||!good)goto done;
    glUseProgram(pg);glUniform1i(glGetUniformLocation(pg,"tex"),0);
    glViewport(0,0,16,16);glDrawArrays(GL_TRIANGLE_STRIP,0,4);
    if(glGetError()||!eglSwapBuffers(g.d,g.s))goto done;
    /* A deleted texture remains alive in non-current FBO[0]; bound FBO[1] must detach. */
    glBindFramebuffer(GL_FRAMEBUFFER,fb[1]);glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,tex,0);
    glDeleteTextures(1,&tex);
    if(glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE)goto done;
    glBindTexture(GL_TEXTURE_2D,tex);if(glGetError()!=GL_INVALID_OPERATION)goto done;
    glBindFramebuffer(GL_FRAMEBUFFER,fb[0]);if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE)goto done;
    glReadPixels(3,3,1,1,GL_RGBA,GL_UNSIGNED_BYTE,sample);
    if(sample[0]!=255||sample[1]!=255)goto done;
    glDeleteFramebuffers(2,fb);glGetIntegerv(GL_FRAMEBUFFER_BINDING,&bound);
    ok=bound==0 && !glIsFramebuffer(fb[0]) && !glIsFramebuffer(fb[1]) && glGetError()==GL_NO_ERROR;
 done:release_egl(&g);return ok;
}
