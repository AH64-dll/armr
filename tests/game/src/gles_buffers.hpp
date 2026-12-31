#pragma once
#include <EGL/egl.h>
#include <GLES3/gl31.h>
#include <android/log.h>
#include <array>
#include <cstdint>
#include <cstring>
#include <string_view>

namespace armr_testgame {
template<class T> inline T BufferProc(const char* name) {
    return reinterpret_cast<T>(eglGetProcAddress(name));
}
inline void CheckBuffers(void(*check)(const char*,bool)) {
    GLuint names[2]{};
    glGenBuffers(2,names);
    bool ok=names[0]&&names[1]&&names[0]!=names[1]&&!glIsBuffer(names[0]);
    glBindBuffer(GL_ARRAY_BUFFER,names[0]);
    ok=ok&&glIsBuffer(names[0])&&glGetError()==GL_NO_ERROR;
    // Standard negative-size error cannot dereference a bad data pointer
    // or abort guest dispatch. The old host failed this actual call.
    glBufferData(GL_ARRAY_BUFFER,-1,reinterpret_cast<const void*>(1),GL_STATIC_DRAW);
    ok=ok&&glGetError()==GL_INVALID_VALUE;
    const GLuint invalid=0x7fffffffu;
    glBindBuffer(GL_ARRAY_BUFFER,invalid);
    GLint binding=0;const GLenum bindError=glGetError();
    glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&binding);
    ok=ok&&bindError==GL_INVALID_OPERATION&&static_cast<GLuint>(binding)==names[0]&&!glIsBuffer(invalid)&&glGetError()==GL_NO_ERROR;
    // The standard orphan/null-storage path must allocate real driver
    // bytes without reading or manufacturing any host upload payload.
    glBufferData(GL_ARRAY_BUFFER,64,nullptr,GL_DYNAMIC_DRAW);
    GLint count=0;glGetBufferParameteriv(GL_ARRAY_BUFFER,GL_BUFFER_SIZE,&count);
    const std::array<uint32_t,4> first={0x12345678u,17u,0xfedcba98u,91u};
    glBufferSubData(GL_ARRAY_BUFFER,8,sizeof(first),first.data());
    const bool initial=glGetError()==GL_NO_ERROR&&count==64;
    glBufferSubData(GL_ARRAY_BUFFER,63,4,reinterpret_cast<const void*>(1));
    const bool bounds=glGetError()==GL_INVALID_VALUE&&glGetError()==GL_NO_ERROR;
    check("gles-buffer-names-and-null-orphan",ok&&initial&&bounds);
    const auto* ver=reinterpret_cast<const char*>(glGetString(GL_VERSION));
    const bool es3=ver&&std::strncmp(ver,"OpenGL ES ",10)==0&&ver[10]>='3';
    auto map=BufferProc<decltype(&::glMapBufferRange)>("glMapBufferRange");
    auto unmap=BufferProc<decltype(&::glUnmapBuffer)>("glUnmapBuffer");
    auto copy=BufferProc<decltype(&::glCopyBufferSubData)>("glCopyBufferSubData");
    auto base=BufferProc<decltype(&::glBindBufferBase)>("glBindBufferBase");
    auto range=BufferProc<decltype(&::glBindBufferRange)>("glBindBufferRange");
    auto indexed=BufferProc<decltype(&::glGetIntegeri_v)>("glGetIntegeri_v");
    if(es3) {
        bool values=map&&unmap&&copy&&base&&range&&indexed;
        if(values) {
            glBindBuffer(GL_COPY_READ_BUFFER,names[0]);glBindBuffer(GL_COPY_WRITE_BUFFER,names[1]);
            glBufferData(GL_COPY_WRITE_BUFFER,64,nullptr,GL_DYNAMIC_DRAW);
            copy(GL_COPY_READ_BUFFER,GL_COPY_WRITE_BUFFER,8,16,sizeof(first));
            auto* data=map(GL_COPY_WRITE_BUFFER,16,sizeof(first),GL_MAP_READ_BIT);
            values=data&&!std::memcmp(data,first.data(),sizeof(first));
            if(data)values=unmap(GL_COPY_WRITE_BUFFER)&&values;
            glBindBuffer(GL_COPY_WRITE_BUFFER,0);glBindBuffer(GL_COPY_READ_BUFFER,0);
            base(GL_UNIFORM_BUFFER,0,names[1]);
            GLint bound=0;indexed(GL_UNIFORM_BUFFER_BINDING,0,&bound);
            values=values&&static_cast<GLuint>(bound)==names[1]&&glGetError()==GL_NO_ERROR;
            range(GL_UNIFORM_BUFFER,0,names[0],0,16);
            indexed(GL_UNIFORM_BUFFER_BINDING,0,&bound);
            values=values&&static_cast<GLuint>(bound)==names[0]&&glGetError()==GL_NO_ERROR;
            range(GL_UNIFORM_BUFFER,0,invalid,0,16);
            values=values&&glGetError()==GL_INVALID_OPERATION;
            base(GL_UNIFORM_BUFFER,0,0);glBindBuffer(GL_UNIFORM_BUFFER,0);
        }
        check("gles-buffer-copy-and-indexed-binding",values);
    } else {
        check("gles-buffer-es2-indexed-unavailable",!copy&&!base&&!range);
    }

    auto storage=BufferProc<void(*)(GLenum,GLsizeiptr,const void*,GLbitfield)>("glBufferStorageEXT");
    auto alias=BufferProc<void(*)(GLenum,GLsizeiptr,const void*,GLbitfield)>("glBufferStorage");
    const auto* raw=reinterpret_cast<const char*>(glGetString(GL_EXTENSIONS));
    const auto ext=raw?std::string_view(raw):std::string_view{};
    bool supported=false;
    for(size_t pos=0;pos<ext.size();) {
        auto end=ext.find(' ',pos);if(end==std::string_view::npos)end=ext.size();
        if(ext.substr(pos,end-pos)=="GL_EXT_buffer_storage"){supported=true;break;}
        pos=end+1;
    }
    if(supported&&es3) {
        GLuint imm=0;glGenBuffers(1,&imm);glBindBuffer(GL_ARRAY_BUFFER,imm);
        bool immutable=storage&&alias&&map&&unmap&&imm;
        if(immutable) {
            // Actual EXT immutable flag and data, never mutable fallback.
            storage(GL_ARRAY_BUFFER,sizeof(first),first.data(),GL_MAP_READ_BIT|0x0100u);
            GLint flag=0;glGetBufferParameteriv(GL_ARRAY_BUFFER,0x821f,&flag);
            immutable=flag==GL_TRUE&&glGetError()==GL_NO_ERROR;
            glBufferData(GL_ARRAY_BUFFER,64,nullptr,GL_STATIC_DRAW);
            immutable=immutable&&glGetError()==GL_INVALID_OPERATION;
            const uint32_t changed=0xabcd1234u;
            glBufferSubData(GL_ARRAY_BUFFER,0,4,&changed);
            auto* data=map(GL_ARRAY_BUFFER,0,sizeof(first),GL_MAP_READ_BIT);
            std::array<uint32_t,4> expected=first;expected[0]=changed;
            immutable=immutable&&data&&!std::memcmp(data,expected.data(),sizeof(expected));
            if(data)immutable=unmap(GL_ARRAY_BUFFER)&&immutable;
            immutable=immutable&&glGetError()==GL_NO_ERROR;
        }
        glDeleteBuffers(1,&imm);
        check("gles-buffer-real-immutable-storage",immutable);
    } else if(!supported) {
        check("gles-buffer-storage-unavailable",!storage&&!alias);
    }
    glBindBuffer(GL_ARRAY_BUFFER,0);glDeleteBuffers(2,names);
    const bool retired=!glIsBuffer(names[0])&&!glIsBuffer(names[1])&&glGetError()==GL_NO_ERROR;
    glBindBuffer(GL_ARRAY_BUFFER,names[0]);
    const bool stale=glGetError()==GL_INVALID_OPERATION;
    glDeleteBuffers(1,&invalid); // ignored unknown, never sent to driver
    check("gles-buffer-retired-names",retired&&stale&&glGetError()==GL_NO_ERROR);
}
} // namespace armr_testgame
