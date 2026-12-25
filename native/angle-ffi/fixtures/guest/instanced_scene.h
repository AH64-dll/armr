// SPDX-License-Identifier: MIT -- source-owned instance data and shaders.
#pragma once
#include <GLES2/gl2.h>
#include <stddef.h>
extern void glGenVertexArrays(GLsizei,GLuint*);
extern void glBindVertexArray(GLuint);
extern void glDeleteVertexArrays(GLsizei,const GLuint*);
extern void glVertexAttribDivisor(GLuint,GLuint);
extern void glDrawArraysInstanced(GLenum,GLint,GLsizei,GLsizei);
extern void glDrawElementsInstanced(GLenum,GLsizei,GLenum,const void*,GLsizei);
extern void glVertexAttribDivisorANGLE(GLuint,GLuint);
extern void glDrawArraysInstancedANGLE(GLenum,GLint,GLsizei,GLsizei);
extern void glDrawElementsInstancedANGLE(GLenum,GLsizei,GLenum,const void*,GLsizei);
static GLuint inst_shader(GLenum ty,const char *src){
    GLint ok=0;GLuint h=glCreateShader(ty);glShaderSource(h,1,&src,NULL);glCompileShader(h);
    glGetShaderiv(h,GL_COMPILE_STATUS,&ok);return ok?h:0;
}
static int paint_instances(unsigned phase){
    GLuint vao=0,b[4]={0},v=0,f=0,pg=0;int ok=0;GLint linked=0;
    const float verts[]={-.25f,-1,.25f,-1,-.25f,1,.25f,1};
    const float shifts[]={-.75f,-.25f,.25f,.75f};
    const float color0[]={1,0,0,0,1,0},color1[]={0,0,1,1,1,0};
    const unsigned char indices[]={0,1,2,3};
    glGenVertexArrays(1,&vao);if(!vao)goto done;glBindVertexArray(vao);
    glGenBuffers(4,b);if(!b[0]||!b[1]||!b[2]||!b[3])goto done;
    glBindBuffer(GL_ARRAY_BUFFER,b[0]);glBufferData(GL_ARRAY_BUFFER,sizeof verts,verts,GL_STATIC_DRAW);
    glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,0);glEnableVertexAttribArray(0);
    glBindBuffer(GL_ARRAY_BUFFER,b[1]);glBufferData(GL_ARRAY_BUFFER,sizeof shifts,shifts,GL_STATIC_DRAW);
    glVertexAttribPointer(1,1,GL_FLOAT,GL_FALSE,0,0);glEnableVertexAttribArray(1);
    glBindBuffer(GL_ARRAY_BUFFER,b[2]);glBufferData(GL_ARRAY_BUFFER,sizeof color0,phase?color1:color0,GL_STATIC_DRAW);
    glVertexAttribPointer(2,3,GL_FLOAT,GL_FALSE,0,0);glEnableVertexAttribArray(2);
    if(phase){glVertexAttribDivisorANGLE(1,1);glVertexAttribDivisorANGLE(2,2);}
    else{glVertexAttribDivisor(1,1);glVertexAttribDivisor(2,2);}
    GLfloat divisor=0;glGetVertexAttribfv(2,0x88fe,&divisor);if(divisor!=2)goto done;
    glVertexAttribDivisor(8,1);if(glGetError()!=GL_INVALID_VALUE)goto done;
    glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,b[3]);glBufferData(GL_ELEMENT_ARRAY_BUFFER,sizeof indices,indices,GL_STATIC_DRAW);
    v=inst_shader(GL_VERTEX_SHADER,"attribute vec2 xy;attribute float shift;attribute vec3 ink;varying vec3 c;void main(){c=ink;gl_Position=vec4(xy+vec2(shift,0.),0.,1.);}");
    f=inst_shader(GL_FRAGMENT_SHADER,"precision mediump float;varying vec3 c;void main(){gl_FragColor=vec4(c,1.);}");
    if(!v||!f)goto done;pg=glCreateProgram();glAttachShader(pg,v);glAttachShader(pg,f);
    glBindAttribLocation(pg,0,"xy");glBindAttribLocation(pg,1,"shift");glBindAttribLocation(pg,2,"ink");
    glLinkProgram(pg);glGetProgramiv(pg,GL_LINK_STATUS,&linked);if(!linked)goto done;glUseProgram(pg);
    glDisable(GL_DITHER);glDisable(GL_SCISSOR_TEST);glClearColor(0,0,0,1);glClear(GL_COLOR_BUFFER_BIT);
    glViewport(0,0,16,16);
    /* Five instances would access the nonexistent fifth shift. Even with
       four vertex indices valid, the independent instance range must fail. */
    glDrawArraysInstanced(GL_TRIANGLE_STRIP,0,4,5);if(glGetError()!=GL_INVALID_OPERATION)goto done;
    glDrawElementsInstancedANGLE(GL_TRIANGLE_STRIP,4,GL_UNSIGNED_BYTE,0,5);if(glGetError()!=GL_INVALID_OPERATION)goto done;
    glDrawArraysInstanced(GL_TRIANGLES,0,1<<20,4096);if(glGetError()!=GL_INVALID_VALUE)goto done;
    if(phase)glDrawElementsInstancedANGLE(GL_TRIANGLE_STRIP,4,GL_UNSIGNED_BYTE,0,4);
    else glDrawArraysInstanced(GL_TRIANGLE_STRIP,0,4,4);
    ok=glGetError()==GL_NO_ERROR;
 done:
    glUseProgram(0);if(pg)glDeleteProgram(pg);if(v)glDeleteShader(v);if(f)glDeleteShader(f);
    glBindVertexArray(0);if(vao)glDeleteVertexArrays(1,&vao);glDeleteBuffers(4,b);
    return ok&&glGetError()==GL_NO_ERROR;
}
