#pragma once
#include "gles_draw_buffers.hpp"
#include <GLES3/gl32.h>

namespace armr_testgame {
inline void CheckTextures(int width,int height,void(*check)(const char*,bool)) {
    const auto* version=reinterpret_cast<const char*>(glGetString(GL_VERSION));
    const bool es32=version&&std::strncmp(version,"OpenGL ES ",10)==0&&
        (version[10]>'3'||(version[10]=='3'&&version[12]>='2'));
    constexpr GLuint sentinel=0xabcd1234u;
    GLuint values[3]={sentinel,0,sentinel};
    glGenTextures(-1,&values[1]);
    check("gles-texture-negative-count",glGetError()==GL_INVALID_VALUE&&values[1]==0);
    glGenTextures(1,&values[1]);
    const auto texture=values[1];
    check("gles-texture-name-reserved",glGetError()==GL_NO_ERROR&&texture&&values[0]==sentinel&&
        values[2]==sentinel&&glIsTexture(texture)==GL_FALSE);
    glActiveTexture(GL_TEXTURE0);glBindTexture(GL_TEXTURE_2D,texture);
    check("gles-texture-name-realized",glIsTexture(texture)==GL_TRUE&&glGetError()==GL_NO_ERROR);
    glBindTexture(GL_TEXTURE_2D,0xffffffffu);
    const auto invalidBind=glGetError();
    GLint binding=0;glGetIntegerv(GL_TEXTURE_BINDING_2D,&binding);
    check("gles-texture-name-refusal",invalidBind==GL_INVALID_OPERATION&&
        static_cast<GLuint>(binding)==texture&&glIsTexture(0xffffffffu)==GL_FALSE);
    glTexParameterfv(GL_TEXTURE_2D,0xdead,reinterpret_cast<const GLfloat*>(1));
    check("gles-texture-invalid-enum",glGetError()==GL_INVALID_ENUM);
    glTexParameterf(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,static_cast<GLfloat>(GL_NEAREST));
    const size_t page=static_cast<size_t>(sysconf(_SC_PAGESIZE));
    auto* mem=page?static_cast<uint8_t*>(mmap(nullptr,page*2,PROT_READ|PROT_WRITE,
        MAP_PRIVATE|MAP_ANONYMOUS,-1,0)):static_cast<uint8_t*>(MAP_FAILED);
    const bool guarded=mem!=MAP_FAILED&&mprotect(mem+page,page,PROT_NONE)==0;
    if(guarded) {
        auto* scalar=reinterpret_cast<GLint*>(mem+page-4);
        *scalar=0;
        glGetTexParameteriv(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,scalar);
        const bool reads=*scalar==GL_NEAREST&&glGetError()==GL_NO_ERROR;
        *scalar=GL_LINEAR;
        glTexParameteriv(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,scalar);
        glGetTexParameteriv(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,scalar);
        check("gles-texture-scalar-guard",reads&&*scalar==GL_LINEAR&&glGetError()==GL_NO_ERROR);
    } else check("gles-texture-scalar-guard",false);
    const auto setI=DrawBufferProc<decltype(&::glTexParameterIiv)>("glTexParameterIiv");
    const auto setU=DrawBufferProc<decltype(&::glTexParameterIuiv)>("glTexParameterIuiv");
    const auto getI=DrawBufferProc<decltype(&::glGetTexParameterIiv)>("glGetTexParameterIiv");
    const auto getU=DrawBufferProc<decltype(&::glGetTexParameterIuiv)>("glGetTexParameterIuiv");
    if(es32&&guarded&&setI&&setU&&getI&&getU) {
        auto* vec=reinterpret_cast<GLfloat*>(mem+page-16);
        const std::array<GLfloat,4> border{.25f,.5f,.75f,1.f};
        std::memcpy(vec,border.data(),16);
        glTexParameterfv(GL_TEXTURE_2D,GL_TEXTURE_BORDER_COLOR,vec);
        std::memset(vec,0,16);glGetTexParameterfv(GL_TEXTURE_2D,GL_TEXTURE_BORDER_COLOR,vec);
        check("gles-texture-vector-guard",std::memcmp(vec,border.data(),16)==0&&glGetError()==GL_NO_ERROR);
        glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_BORDER);
        glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_BORDER);
        glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
        glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
        const uint8_t red[]={255,0,0,255};
        glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,1,1,0,GL_RGBA,GL_UNSIGNED_BYTE,red);
        const char* vsSource="#version 300 es\nlayout(location=0) in vec2 p;void main(){gl_Position=vec4(p,0,1);}";
        const char* fsSource="#version 300 es\nprecision highp float;uniform sampler2D tex;out vec4 c;void main(){c=texture(tex,vec2(-1.0));}";
        GLuint vs=DrawBufferShader(GL_VERTEX_SHADER,vsSource),fs=DrawBufferShader(GL_FRAGMENT_SHADER,fsSource);
        GLuint program=glCreateProgram();
        if(vs&&fs&&program){glAttachShader(program,vs);glAttachShader(program,fs);glLinkProgram(program);}
        GLint linked=0;if(program)glGetProgramiv(program,GL_LINK_STATUS,&linked);
        GLuint buffer=0;
        std::array<uint8_t,4> pixel{};
        if(linked) {
            glUseProgram(program);glUniform1i(glGetUniformLocation(program,"tex"),0);
            const GLfloat triangle[]={-1,-1,3,-1,-1,3};
            glGenBuffers(1,&buffer);glBindBuffer(GL_ARRAY_BUFFER,buffer);
            glBufferData(GL_ARRAY_BUFFER,sizeof(triangle),triangle,GL_STATIC_DRAW);
            glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,nullptr);
            glViewport(0,0,4,4);glDrawArrays(GL_TRIANGLES,0,3);
            glReadPixels(2,2,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel.data());
            glDisableVertexAttribArray(0);glBindBuffer(GL_ARRAY_BUFFER,0);
            glDeleteBuffers(1,&buffer);glUseProgram(0);glViewport(0,0,width,height);
        }
        if(program)glDeleteProgram(program);
        if(vs)glDeleteShader(vs);
        if(fs)glDeleteShader(fs);
        __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_TEXTURE_BORDER_RGBA=%u,%u,%u,%u",
            pixel[0],pixel[1],pixel[2],pixel[3]);
        check("gles-texture-border-render",linked&&pixel==std::array<uint8_t,4>{64,128,191,255}&&glGetError()==GL_NO_ERROR);
        const std::array<GLint,4> signedBorder{-9,2,17,-4};
        const std::array<GLuint,4> unsignedBorder{10,0x12345678u,44,0xffffffffu};
        std::memcpy(vec,signedBorder.data(),16);
        setI(GL_TEXTURE_2D,GL_TEXTURE_BORDER_COLOR,reinterpret_cast<GLint*>(vec));
        std::memset(vec,0,16);getI(GL_TEXTURE_2D,GL_TEXTURE_BORDER_COLOR,reinterpret_cast<GLint*>(vec));
        const bool signedOk=std::memcmp(vec,signedBorder.data(),16)==0&&glGetError()==GL_NO_ERROR;
        std::memcpy(vec,unsignedBorder.data(),16);
        setU(GL_TEXTURE_2D,GL_TEXTURE_BORDER_COLOR,reinterpret_cast<GLuint*>(vec));
        std::memset(vec,0,16);getU(GL_TEXTURE_2D,GL_TEXTURE_BORDER_COLOR,reinterpret_cast<GLuint*>(vec));
        check("gles-texture-integer-border",signedOk&&std::memcmp(vec,unsignedBorder.data(),16)==0&&glGetError()==GL_NO_ERROR);
    } else if(es32) check("gles-texture-core32",false);
    else check("gles-texture-core32-not-advertised",!setI&&!setU&&!getI&&!getU);
    if(mem!=MAP_FAILED)munmap(mem,page*2);
    glDeleteTextures(1,&texture);
    glBindTexture(GL_TEXTURE_2D,texture);
    check("gles-texture-retired-name",glGetError()==GL_INVALID_OPERATION&&glIsTexture(texture)==GL_FALSE);
}
}
