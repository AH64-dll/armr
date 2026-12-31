#pragma once
#include <EGL/egl.h>
#include <GLES3/gl31.h>
#include <android/log.h>
#include <array>
#include <cstdint>
#include <cstring>
#include <sys/mman.h>
#include <unistd.h>

namespace armr_testgame {
template<class T> inline T DrawBufferProc(const char* name) {
    return reinterpret_cast<T>(eglGetProcAddress(name));
}
inline GLuint DrawBufferShader(GLenum type,const char* source) {
    GLuint shader=glCreateShader(type);
    if(!shader)return 0;
    glShaderSource(shader,1,&source,nullptr);glCompileShader(shader);
    GLint good=0;glGetShaderiv(shader,GL_COMPILE_STATUS,&good);
    if(!good){glDeleteShader(shader);return 0;}
    return shader;
}
inline void CheckDrawBuffers(int width,int height,void(*check)(const char*,bool)) {
    const auto* version=reinterpret_cast<const char*>(glGetString(GL_VERSION));
    const bool es3=version&&std::strncmp(version,"OpenGL ES ",10)==0&&version[10]>='3';
    const bool indexed=es3&&(version[10]>'3'||version[12]>='2');
    constexpr const char* clearNames[]={"glClearBufferfv","glClearBufferiv","glClearBufferuiv","glClearBufferfi","glDrawBuffers","glReadBuffer"};
    constexpr const char* indexedNames[]={"glColorMaski","glEnablei","glDisablei","glIsEnabledi","glBlendEquationi","glBlendEquationSeparatei","glBlendFunci","glBlendFuncSeparatei"};
    if(!es3) {
        bool refused=true;
        for(const auto* n:clearNames)refused=refused&&!eglGetProcAddress(n);
        for(const auto* n:indexedNames)refused=refused&&!eglGetProcAddress(n);
        check("gles-draw-buffer-older-profile",refused);return;
    }
    bool available=true;
    for(const auto* n:clearNames)available=available&&eglGetProcAddress(n);
    if(!available){check("gles-draw-buffer-clear-profile",false);return;}
    // Native game deliberately links GLESv2 and resolves later standard
    // functions through the guest EGL procedure table, as real engines do.
    auto glClearBufferfv=DrawBufferProc<decltype(&::glClearBufferfv)>("glClearBufferfv");
    auto glClearBufferiv=DrawBufferProc<decltype(&::glClearBufferiv)>("glClearBufferiv");
    auto glClearBufferuiv=DrawBufferProc<decltype(&::glClearBufferuiv)>("glClearBufferuiv");
    auto glClearBufferfi=DrawBufferProc<decltype(&::glClearBufferfi)>("glClearBufferfi");
    auto glDrawBuffers=DrawBufferProc<decltype(&::glDrawBuffers)>("glDrawBuffers");
    auto glReadBuffer=DrawBufferProc<decltype(&::glReadBuffer)>("glReadBuffer");


    const char* vertex="#version 300 es\nlayout(location=0) in vec2 p;void main(){gl_Position=vec4(p,0.0,1.0);}";
    const char* fragment="#version 300 es\nprecision highp float;layout(location=0) out vec4 a;layout(location=1) out vec4 b;void main(){a=vec4(1,0,0,1);b=vec4(0,1,0,1);}";
    GLuint vs=DrawBufferShader(GL_VERTEX_SHADER,vertex),fs=DrawBufferShader(GL_FRAGMENT_SHADER,fragment);
    GLuint program=glCreateProgram();
    if(vs&&fs&&program){glAttachShader(program,vs);glAttachShader(program,fs);glLinkProgram(program);}
    GLint linked=0;if(program)glGetProgramiv(program,GL_LINK_STATUS,&linked);
    if(!linked){check("gles-draw-buffer-mrt-shader",false);if(program)glDeleteProgram(program);if(vs)glDeleteShader(vs);if(fs)glDeleteShader(fs);return;}
    glUseProgram(program);
    GLuint vbo=0,fb=0,rb=0,textures[2]{};
    const GLfloat tri[]={-1,-1,3,-1,-1,3};
    glGenBuffers(1,&vbo);glBindBuffer(GL_ARRAY_BUFFER,vbo);
    glBufferData(GL_ARRAY_BUFFER,sizeof(tri),tri,GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,nullptr);
    glGenFramebuffers(1,&fb);glBindFramebuffer(GL_FRAMEBUFFER,fb);
    glGenTextures(2,textures);
    for(unsigned i=0;i<2;++i){
        glBindTexture(GL_TEXTURE_2D,textures[i]);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
        glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
        glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA8,4,4,0,GL_RGBA,GL_UNSIGNED_BYTE,nullptr);
        glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0+i,GL_TEXTURE_2D,textures[i],0);
    }
    glGenRenderbuffers(1,&rb);glBindRenderbuffer(GL_RENDERBUFFER,rb);
    glRenderbufferStorage(GL_RENDERBUFFER,GL_DEPTH24_STENCIL8,4,4);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_DEPTH_STENCIL_ATTACHMENT,GL_RENDERBUFFER,rb);
    const GLenum attachments[2]={GL_COLOR_ATTACHMENT0,GL_COLOR_ATTACHMENT1};
    glDrawBuffers(2,attachments);glViewport(0,0,4,4);
    const bool complete=glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE&&glGetError()==GL_NO_ERROR;
    check("gles-draw-buffer-mrt-attachments",complete);
    const GLfloat blue[4]={0,0,1,1},white[4]={1,1,1,1};
    auto read=[&](unsigned i, std::array<uint8_t,4> expected) {
        glReadBuffer(GL_COLOR_ATTACHMENT0+i);
        std::array<uint8_t,4> seen{};
        glReadPixels(2,2,1,1,GL_RGBA,GL_UNSIGNED_BYTE,seen.data());
        __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_MRT_PIXEL attachment=%u rgba=%u,%u,%u,%u",i,seen[0],seen[1],seen[2],seen[3]);
        return seen==expected&&glGetError()==GL_NO_ERROR;
    };
    // Last four readable bytes immediately before a genuinely inaccessible
    // adjacent guest page. A depth/stencil scalar is not a four-value vector.
    const auto page=static_cast<size_t>(sysconf(_SC_PAGESIZE));
    auto* mapped=page?static_cast<uint8_t*>(mmap(nullptr,page*2,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS,-1,0)):static_cast<uint8_t*>(MAP_FAILED);
    bool guarded=mapped!=MAP_FAILED&&mprotect(mapped+page,page,PROT_NONE)==0;
    auto* scalar=guarded?mapped+page-4:nullptr;
    glDisable(GL_BLEND);glColorMask(GL_TRUE,GL_TRUE,GL_TRUE,GL_TRUE);
    glDepthMask(GL_TRUE);glStencilMask(0xff);glDepthFunc(GL_LESS);
    glStencilFunc(GL_EQUAL,7,0xff);glStencilOp(GL_KEEP,GL_KEEP,GL_KEEP);
    glEnable(GL_DEPTH_TEST);glEnable(GL_STENCIL_TEST);
    if(complete&&guarded) {
        const GLfloat depth=.75f;const GLint stencil=7;
        glClearBufferfv(GL_COLOR,0,blue);glClearBufferfv(GL_COLOR,1,blue);
        std::memcpy(scalar,&depth,4);glClearBufferfv(GL_DEPTH,0,reinterpret_cast<const GLfloat*>(scalar));
        std::memcpy(scalar,&stencil,4);glClearBufferiv(GL_STENCIL,0,reinterpret_cast<const GLint*>(scalar));
        glDrawArrays(GL_TRIANGLES,0,3);
        guarded=read(0,{255,0,0,255})&&read(1,{0,255,0,255});
        // Combined scalar form: real S0 depth and x2 stencil. Depth .25
        // rejects z=.5, and stencil 3 rejects equality with 7.
        glClearBufferfv(GL_COLOR,0,blue);glClearBufferfi(GL_DEPTH_STENCIL,0,.25f,7);
        glDrawArrays(GL_TRIANGLES,0,3);guarded=guarded&&read(0,{0,0,255,255});
        glClearBufferfi(GL_DEPTH_STENCIL,0,.75f,3);
        glDrawArrays(GL_TRIANGLES,0,3);guarded=guarded&&read(0,{0,0,255,255});
        glClearBufferfi(GL_DEPTH_STENCIL,0,.75f,7);
        glDrawArrays(GL_TRIANGLES,0,3);guarded=guarded&&read(0,{255,0,0,255});
    }
    if(mapped!=MAP_FAILED)munmap(mapped,page*2);
    check("gles-draw-buffer-depth-stencil-width",complete&&guarded);
    glDisable(GL_DEPTH_TEST);glDisable(GL_STENCIL_TEST);

    if(indexed) {
        auto mask=DrawBufferProc<void(*)(GLuint,GLboolean,GLboolean,GLboolean,GLboolean)>("glColorMaski");
        auto enable=DrawBufferProc<void(*)(GLenum,GLuint)>("glEnablei");
        auto disable=DrawBufferProc<void(*)(GLenum,GLuint)>("glDisablei");
        auto is=DrawBufferProc<GLboolean(*)(GLenum,GLuint)>("glIsEnabledi");
        auto eq=DrawBufferProc<void(*)(GLuint,GLenum)>("glBlendEquationi");
        auto eqsep=DrawBufferProc<void(*)(GLuint,GLenum,GLenum)>("glBlendEquationSeparatei");
        auto func=DrawBufferProc<void(*)(GLuint,GLenum,GLenum)>("glBlendFunci");
        auto funcsep=DrawBufferProc<void(*)(GLuint,GLenum,GLenum,GLenum,GLenum)>("glBlendFuncSeparatei");
        bool ok=complete&&mask&&enable&&disable&&is&&eq&&eqsep&&func&&funcsep;
        if(ok) {
            mask(0,1,1,1,1);mask(1,1,1,1,1);
            glClearBufferfv(GL_COLOR,0,blue);glClearBufferfv(GL_COLOR,1,blue);
            enable(GL_BLEND,0);disable(GL_BLEND,1);eq(0,GL_FUNC_ADD);func(0,GL_ONE,GL_ONE);
            mask(1,0,1,0,1);
            ok=is(GL_BLEND,0)&&!is(GL_BLEND,1);
            glDrawArrays(GL_TRIANGLES,0,3);
            ok=ok&&read(0,{255,0,255,255})&&read(1,{0,255,255,255});
            mask(1,1,1,1,1);glClearBufferfv(GL_COLOR,0,blue);glClearBufferfv(GL_COLOR,1,white);
            disable(GL_BLEND,0);enable(GL_BLEND,1);
            eqsep(1,GL_FUNC_REVERSE_SUBTRACT,GL_FUNC_ADD);funcsep(1,GL_ONE,GL_ONE,GL_ONE,GL_ZERO);
            glDrawArrays(GL_TRIANGLES,0,3);
            ok=ok&&read(0,{255,0,0,255})&&read(1,{255,0,255,255});
            GLint max=0;glGetIntegerv(GL_MAX_DRAW_BUFFERS,&max);
            enable(GL_BLEND,static_cast<GLuint>(max));
            ok=ok&&glGetError()==GL_INVALID_VALUE;
            const bool invalid=is(GL_DEPTH_TEST,0);
            ok=ok&&!invalid&&glGetError()==GL_INVALID_ENUM&&is(GL_BLEND,1)&&glGetError()==GL_NO_ERROR;
            disable(GL_BLEND,1);eqsep(1,GL_FUNC_ADD,GL_FUNC_ADD);funcsep(1,GL_ONE,GL_ZERO,GL_ONE,GL_ZERO);
            eq(0,GL_FUNC_ADD);func(0,GL_ONE,GL_ZERO);
        }
        check("gles32-indexed-blend-mrt",ok);
    } else {
        bool refused=true;for(const auto* n:indexedNames)refused=refused&&!eglGetProcAddress(n);
        check("gles32-indexed-older-profile",refused);
    }

    // Exact driver integer color clears (signed and unsigned).
    glBindRenderbuffer(GL_RENDERBUFFER,0);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_DEPTH_STENCIL_ATTACHMENT,GL_RENDERBUFFER,0);
    glBindTexture(GL_TEXTURE_2D,textures[0]);
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA8I,4,4,0,GL_RGBA_INTEGER,GL_BYTE,nullptr);
    glBindTexture(GL_TEXTURE_2D,textures[1]);
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA8UI,4,4,0,GL_RGBA_INTEGER,GL_UNSIGNED_BYTE,nullptr);
    const GLint signed_color[]={-17,31,-80,127};const GLuint unsigned_color[]={17,31,80,255};
    const bool integer_complete=glCheckFramebufferStatus(GL_FRAMEBUFFER)==GL_FRAMEBUFFER_COMPLETE;
    glClearBufferiv(GL_COLOR,0,signed_color);glClearBufferuiv(GL_COLOR,1,unsigned_color);
    GLint si[4]{};GLuint ui[4]{};
    glReadBuffer(GL_COLOR_ATTACHMENT0);glReadPixels(1,1,1,1,GL_RGBA_INTEGER,GL_INT,si);
    glReadBuffer(GL_COLOR_ATTACHMENT1);glReadPixels(1,1,1,1,GL_RGBA_INTEGER,GL_UNSIGNED_INT,ui);
    bool integers=integer_complete&&!std::memcmp(si,signed_color,sizeof(si))&&!std::memcmp(ui,unsigned_color,sizeof(ui))&&glGetError()==GL_NO_ERROR;
    // Ordinary driver argument errors cannot force a read of forged memory.
    glClearBufferiv(GL_STENCIL,1,reinterpret_cast<const GLint*>(1));
    const bool invalid_index=glGetError()==GL_INVALID_VALUE;
    glClearBufferuiv(GL_DEPTH,0,reinterpret_cast<const GLuint*>(1));
    const bool invalid_enum=glGetError()==GL_INVALID_ENUM;
    check("gles-draw-buffer-typed-integer-clear",integers&&invalid_index&&invalid_enum&&glGetError()==GL_NO_ERROR);
    glBindFramebuffer(GL_FRAMEBUFFER,0);glBindTexture(GL_TEXTURE_2D,0);
    glDeleteRenderbuffers(1,&rb);glDeleteFramebuffers(1,&fb);glDeleteTextures(2,textures);
    glDisableVertexAttribArray(0);glBindBuffer(GL_ARRAY_BUFFER,0);glDeleteBuffers(1,&vbo);
    glUseProgram(0);glDeleteProgram(program);glDeleteShader(vs);glDeleteShader(fs);
    glViewport(0,0,width,height);
}
} // namespace armr_testgame
