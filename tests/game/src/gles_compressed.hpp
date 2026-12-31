#pragma once
#include "gles_draw_buffers.hpp"

namespace armr_testgame {
inline void CheckCompressedTextures(int width,int height,void(*check)(const char*,bool)) {
    const auto* version=reinterpret_cast<const char*>(glGetString(GL_VERSION));
    const bool es3=version&&std::strncmp(version,"OpenGL ES ",10)==0&&version[10]>='3';
    auto image3=DrawBufferProc<decltype(&::glCompressedTexImage3D)>("glCompressedTexImage3D");
    auto sub3=DrawBufferProc<decltype(&::glCompressedTexSubImage3D)>("glCompressedTexSubImage3D");
    if(!es3){check("gles-compressed-older-profile",!image3&&!sub3);return;}
    if(!image3||!sub3){check("gles-compressed-core",false);return;}
    // Project-owned ETC2 individual-mode blocks with equal subblocks,
    // table 0 / selector 0 (+2): red, green and blue.
    constexpr std::array<uint8_t,8> red{0xff,0,0,0,0,0,0,0};
    constexpr std::array<uint8_t,8> green{0,0xff,0,0,0,0,0,0};
    constexpr std::array<uint8_t,8> blue{0,0,0xff,0,0,0,0,0};
    std::array<uint8_t,32> source{};
    std::memcpy(source.data()+4,red.data(),8);
    std::memcpy(source.data()+12,green.data(),8);
    std::memcpy(source.data()+20,blue.data(),8);
    GLuint tex[2]{},pbo=0,vbo=0;
    glGenTextures(2,tex);glActiveTexture(GL_TEXTURE0);glBindTexture(GL_TEXTURE_2D,tex[0]);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
    glGenBuffers(1,&pbo);glBindBuffer(GL_PIXEL_UNPACK_BUFFER,pbo);
    glBufferData(GL_PIXEL_UNPACK_BUFFER,source.size(),source.data(),GL_STATIC_DRAW);
    // Nonzero offset must not be considered a guest pointer. This is the
    // actual previous host's first ordinary failure.
    glCompressedTexImage2D(GL_TEXTURE_2D,0,GL_COMPRESSED_RGB8_ETC2,4,4,0,8,reinterpret_cast<const void*>(4));
    check("gles-compressed-pbo-define",glGetError()==GL_NO_ERROR);
    const char* vsSource="#version 300 es\nlayout(location=0) in vec2 p;void main(){gl_Position=vec4(p,0,1);}";
    const char* fs2="#version 300 es\nprecision highp float;uniform sampler2D tex;out vec4 c;void main(){c=texture(tex,vec2(.5));}";
    const char* fs3="#version 300 es\nprecision highp float;precision highp sampler2DArray;uniform sampler2DArray tex;uniform float layer;out vec4 c;void main(){c=texture(tex,vec3(.5,.5,layer));}";
    auto build=[&](const char* fragment){
        GLuint vs=DrawBufferShader(GL_VERTEX_SHADER,vsSource),fs=DrawBufferShader(GL_FRAGMENT_SHADER,fragment);
        GLuint p=glCreateProgram();if(vs&&fs&&p){glAttachShader(p,vs);glAttachShader(p,fs);glLinkProgram(p);}
        GLint linked=0;if(p)glGetProgramiv(p,GL_LINK_STATUS,&linked);
        if(vs)glDeleteShader(vs);
        if(fs)glDeleteShader(fs);
        if(!linked){if(p)glDeleteProgram(p);return GLuint{0};}
        return p;
    };
    const GLuint program2=build(fs2),program3=build(fs3);
    const GLfloat triangle[]={-1,-1,3,-1,-1,3};
    glGenBuffers(1,&vbo);glBindBuffer(GL_ARRAY_BUFFER,vbo);
    glBufferData(GL_ARRAY_BUFFER,sizeof(triangle),triangle,GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,nullptr);
    glViewport(0,0,4,4);
    auto pixel=[&](GLuint program,int layer,const char* phase,std::array<uint8_t,4> expected){
        if(!program)return false;
        glUseProgram(program);glUniform1i(glGetUniformLocation(program,"tex"),0);
        if(layer>=0)glUniform1f(glGetUniformLocation(program,"layer"),static_cast<GLfloat>(layer));
        const std::array<uint8_t,4> empty{};
        std::array<uint8_t,4> seen=empty;
        glDrawArrays(GL_TRIANGLES,0,3);glReadPixels(2,2,1,1,GL_RGBA,GL_UNSIGNED_BYTE,seen.data());
        __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_COMPRESSED_PIXEL phase=%s rgba=%u,%u,%u,%u",
            phase,seen[0],seen[1],seen[2],seen[3]);
        return glGetError()==GL_NO_ERROR&&seen==expected;
    };
    constexpr std::array<uint8_t,4> r{255,2,2,255},g{2,255,2,255},b{2,2,255,255};
    check("gles-compressed-pbo-red",pixel(program2,-1,"pbo-red",r));
    glCompressedTexSubImage2D(GL_TEXTURE_2D,0,0,0,4,4,GL_COMPRESSED_RGB8_ETC2,8,reinterpret_cast<const void*>(12));
    check("gles-compressed-pbo-green",glGetError()==GL_NO_ERROR&&pixel(program2,-1,"pbo-green",g));
    glCompressedTexSubImage2D(GL_TEXTURE_2D,0,0,0,4,4,GL_COMPRESSED_RGB8_ETC2,8,reinterpret_cast<const void*>(28));
    check("gles-compressed-pbo-bound",glGetError()==GL_INVALID_OPERATION&&pixel(program2,-1,"rejected-range",g));
    glBindBuffer(GL_PIXEL_UNPACK_BUFFER,0);
    const size_t page=static_cast<size_t>(sysconf(_SC_PAGESIZE));
    auto* mem=page?static_cast<uint8_t*>(mmap(nullptr,page*2,PROT_READ|PROT_WRITE,
        MAP_PRIVATE|MAP_ANONYMOUS,-1,0)):static_cast<uint8_t*>(MAP_FAILED);
    const bool guarded=mem!=MAP_FAILED&&mprotect(mem+page,page,PROT_NONE)==0;
    if(guarded) {
        std::memcpy(mem+page-8,blue.data(),8);
        glCompressedTexSubImage2D(GL_TEXTURE_2D,0,0,0,4,4,GL_COMPRESSED_RGB8_ETC2,8,mem+page-8);
        check("gles-compressed-client-block",glGetError()==GL_NO_ERROR&&pixel(program2,-1,"guarded-blue",b));
    } else check("gles-compressed-client-block",false);
    glCompressedTexSubImage2D(GL_TEXTURE_2D,0,0,0,4,4,GL_COMPRESSED_RGB8_ETC2,7,reinterpret_cast<const void*>(1));
    check("gles-compressed-size-refusal",glGetError()==GL_INVALID_VALUE&&pixel(program2,-1,"rejected-block-size",b));
    glBindTexture(GL_TEXTURE_2D_ARRAY,tex[1]);
    glTexParameteri(GL_TEXTURE_2D_ARRAY,GL_TEXTURE_MIN_FILTER,GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D_ARRAY,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
    if(guarded) {
        std::memcpy(mem+page-16,red.data(),8);std::memcpy(mem+page-8,green.data(),8);
        image3(GL_TEXTURE_2D_ARRAY,0,GL_COMPRESSED_RGB8_ETC2,4,4,2,0,16,mem+page-16);
        check("gles-compressed-volume-client",glGetError()==GL_NO_ERROR&&
            pixel(program3,0,"client-layer0",r)&&pixel(program3,1,"client-layer1",g));
    } else check("gles-compressed-volume-client",false);
    glBindBuffer(GL_PIXEL_UNPACK_BUFFER,pbo);
    // PBO definition at offset zero uses exactly the two complete blocks.
    uint8_t both[16];std::memcpy(both,red.data(),8);std::memcpy(both+8,blue.data(),8);
    glBufferSubData(GL_PIXEL_UNPACK_BUFFER,0,sizeof(both),both);
    image3(GL_TEXTURE_2D_ARRAY,0,GL_COMPRESSED_RGB8_ETC2,4,4,2,0,16,nullptr);
    check("gles-compressed-volume-pbo-zero",glGetError()==GL_NO_ERROR&&
        pixel(program3,0,"zero-layer0",r)&&pixel(program3,1,"zero-layer1",b));
    glBufferSubData(GL_PIXEL_UNPACK_BUFFER,20,8,green.data());
    sub3(GL_TEXTURE_2D_ARRAY,0,0,0,1,4,4,1,GL_COMPRESSED_RGB8_ETC2,8,reinterpret_cast<const void*>(20));
    check("gles-compressed-volume-pbo-offset",glGetError()==GL_NO_ERROR&&
        pixel(program3,0,"untouched-layer0",r)&&pixel(program3,1,"patched-layer1",g));
    glBindBuffer(GL_PIXEL_UNPACK_BUFFER,0);glDeleteBuffers(1,&pbo);
    if(mem!=MAP_FAILED)munmap(mem,page*2);
    glDisableVertexAttribArray(0);glBindBuffer(GL_ARRAY_BUFFER,0);
    glDeleteBuffers(1,&vbo);glUseProgram(0);
    if(program2)glDeleteProgram(program2);
    if(program3)glDeleteProgram(program3);
    glDeleteTextures(2,tex);glViewport(0,0,width,height);
}
}
