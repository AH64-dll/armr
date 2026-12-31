// Actual driver-backed compute/resource fixture. No visible desktop needed;
// older profiles explicitly verify unavailable procedures instead of claiming
// to have run compute. The full GUI smoke remains a separate fixture.
#include "native_gles.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "import_registry.h"
#include <GLES3/gl31.h>
#include <array>
#include <cstring>
#include <cstdint>
#include <initializer_list>
#include <iostream>
#include <stdexcept>
#include <string>
#include <string_view>

namespace {
using namespace isomr;
void Require(bool condition, std::string_view what) {
    if (!condition) throw std::runtime_error(std::string(what));
}
template<class T, class U>
void Equal(T actual, U expected, std::string_view what) {
    if (actual != expected)
        throw std::runtime_error(std::string(what)+" actual="+std::to_string(actual)+
                                 " expected="+std::to_string(expected));
}
template<class Fn>
Fn DriverProc(const char* name) {
    const auto proc=reinterpret_cast<Fn>(eglGetProcAddress(name));
    Require(proc!=nullptr,name);
    return proc;
}

struct Fixture {
    GuestHeap heap{0x740000000000ULL,1024*1024};
    GuestAddressSpace memory{&heap};
    Aarch64ImportRegistry imports{0x6a0000000000ULL,4096};
    NativeGles gl{&heap,&memory};
    std::string error;

    Fixture() {
        if (!gl.Initialize(&error) || !gl.RegisterImports(&imports,&error) ||
            !imports.Seal(&error)) throw std::runtime_error(error);
    }
    bool Invoke(const char* name,std::initializer_list<std::uint64_t> args,
                std::uint64_t* result=nullptr) {
        Aarch64ImportRegistry::Registers regs{};
        std::size_t i=0;
        for (const auto v:args) regs[i++]=v;
        error.clear();
        const bool ok=imports.Dispatch(name,&regs,&error);
        if (result) *result=regs[0];
        return ok;
    }
    std::uint64_t Call(const char* name,std::initializer_list<std::uint64_t> args) {
        std::uint64_t result=0;
        if (!Invoke(name,args,&result)) throw std::runtime_error(std::string(name)+": "+error);
        return result;
    }
    void Error(GLenum expected,std::string_view label) {
        Equal(Call("glGetError",{}),static_cast<std::uint64_t>(expected),label);
        Equal(Call("glGetError",{}),std::uint64_t{GL_NO_ERROR},"error consumed");
    }
    std::uint64_t Alloc(std::size_t n) {
        const auto addr=heap.Allocate(n);
        Require(addr!=0,"guest allocation");
        return addr;
    }
    void Write(std::uint64_t addr,const void* data,std::size_t n) {
        Require(heap.Write(addr,data,n),"guest write");
    }
    void Read(std::uint64_t addr,void* data,std::size_t n) {
        Require(heap.Read(addr,data,n),"guest read");
    }
    std::uint32_t Word(std::uint64_t addr) {
        std::uint32_t v=0; Read(addr,&v,sizeof(v)); return v;
    }
    std::uint64_t String(const char* s) {
        const auto count=std::strlen(s)+1;
        const auto addr=Alloc(count);
        Write(addr,s,count);
        return addr;
    }
    void Shutdown() {
        if (!gl.Shutdown(&error)) throw std::runtime_error(error);
    }
};

constexpr const char* kComputeNames[]={
    "glDispatchCompute","glDispatchComputeIndirect","glBindImageTexture","glMemoryBarrier",
    "glMemoryBarrierByRegion","glGetProgramInterfaceiv","glGetProgramResourceIndex",
    "glGetProgramResourceLocation","glGetProgramResourceName","glGetProgramResourceiv"
};

bool SupportsCompute(std::string_view version) {
    constexpr std::string_view prefix="OpenGL ES ";
    if (!version.starts_with(prefix)) return false;
    version.remove_prefix(prefix.size());
    return version.size()>=3 && version[1]=='.' &&
        ((version[0]=='3' && version[2]>='1' && version[2]<='9') ||
         (version[0]>='4' && version[0]<='9'));
}

void CheckUnsupported(Fixture& f,std::uint64_t output) {
    const std::uint32_t guard=0xa5a5a5a5;
    f.Write(output,&guard,sizeof(guard));
    f.Call("glDispatchCompute",{1,1,1});
    f.Error(GL_INVALID_OPERATION,"unsupported compute");
    Equal(f.Call("glGetProgramResourceIndex",{0,GL_UNIFORM,1}),
          std::uint64_t{UINT32_MAX},"unsupported index sentinel");
    f.Error(GL_INVALID_OPERATION,"unsupported index");
    Equal(f.Call("glGetProgramResourceLocation",{0,GL_UNIFORM,1}),
          UINT64_MAX,"unsupported location sentinel");
    f.Error(GL_INVALID_OPERATION,"unsupported location");
    f.Call("glGetProgramInterfaceiv",{0,GL_UNIFORM,GL_ACTIVE_RESOURCES,output});
    f.Error(GL_INVALID_OPERATION,"unsupported query");
    Equal(f.Word(output),guard,"unsupported query output unchanged");
}

void CheckCompute(Fixture& f,std::uint64_t out,std::uint64_t len,std::uint64_t payload) {
    const auto native_location=DriverProc<PFNGLGETPROGRAMRESOURCELOCATIONPROC>("glGetProgramResourceLocation");
    const auto native_index=DriverProc<PFNGLGETPROGRAMRESOURCEINDEXPROC>("glGetProgramResourceIndex");
    const auto native_interface=DriverProc<PFNGLGETPROGRAMINTERFACEIVPROC>("glGetProgramInterfaceiv");
    const auto native_props=DriverProc<PFNGLGETPROGRAMRESOURCEIVPROC>("glGetProgramResourceiv");
    const auto native_name=DriverProc<PFNGLGETPROGRAMRESOURCENAMEPROC>("glGetProgramResourceName");

    // A completely owned deterministic shader. CPU-side reference results
    // are small integers and one RGBA8 pixel, not data from a protected app.
    constexpr char source[]=R"(#version 310 es
layout(local_size_x=1) in;
layout(std430,binding=0) buffer Data { uint values[]; } data;
layout(rgba8,binding=0) writeonly uniform highp image2D outimg;
uniform uint bias;
void main() {
    uint i=gl_GlobalInvocationID.x;
    data.values[i]=bias+i*3u;
    if(i==0u) imageStore(outimg,ivec2(0),vec4(.25,.5,.75,1.));
}
)";
    const auto shader=static_cast<GLuint>(f.Call("glCreateShader",{GL_COMPUTE_SHADER}));
    const auto text=f.String(source), array=f.Alloc(8);
    f.Write(array,&text,8);
    f.Call("glShaderSource",{shader,1,array,0});
    f.Call("glCompileShader",{shader});
    GLint ok=0;
    glGetShaderiv(shader,GL_COMPILE_STATUS,&ok);
    Require(ok==GL_TRUE,"compute shader compilation");
    const auto program=static_cast<GLuint>(f.Call("glCreateProgram",{}));
    f.Call("glAttachShader",{program,shader}); f.Call("glLinkProgram",{program});
    glGetProgramiv(program,GL_LINK_STATUS,&ok);
    Require(ok==GL_TRUE,"compute program link");
    f.Call("glUseProgram",{program});

    auto gen=[&](const char* name) {f.Call(name,{1,out});return f.Word(out);};
    const GLuint ssbo=gen("glGenBuffers");
    f.Call("glBindBuffer",{GL_SHADER_STORAGE_BUFFER,ssbo});
    const std::array<std::uint32_t,4> zeros{};
    f.Write(payload,zeros.data(),sizeof(zeros));
    f.Call("glBufferData",{GL_SHADER_STORAGE_BUFFER,sizeof(zeros),payload,GL_DYNAMIC_DRAW});
    f.Call("glBindBufferBase",{GL_SHADER_STORAGE_BUFFER,0,ssbo});
    const GLuint texture=gen("glGenTextures");
    f.Call("glBindTexture",{GL_TEXTURE_2D,texture});
    f.Call("glTexStorage2D",{GL_TEXTURE_2D,1,GL_RGBA8,1,1});
    f.Call("glBindImageTexture",{0,texture,0,0,0,GL_WRITE_ONLY,GL_RGBA8});
    f.Error(GL_NO_ERROR,"SSBO and image bindings");

    const auto bias=f.String("bias");
    const GLint loc=native_location(program,GL_UNIFORM,"bias");
    Require(loc>=0,"active bias resource");
    Equal(f.Call("glGetProgramResourceLocation",{program,GL_UNIFORM,bias}),
          static_cast<std::uint64_t>(loc),"driver resource location");
    const auto missing=f.String("not_a_resource");
    Equal(f.Call("glGetProgramResourceLocation",{program,GL_UNIFORM,missing}),
          UINT64_MAX,"missing signed location");
    Equal(f.Call("glGetProgramResourceIndex",{program,GL_UNIFORM,missing}),
          std::uint64_t{UINT32_MAX},"missing index");
    const auto data=f.String("Data");
    const auto block=static_cast<GLuint>(f.Call("glGetProgramResourceIndex",
                                                  {program,GL_SHADER_STORAGE_BLOCK,data}));
    Equal(block,native_index(program,GL_SHADER_STORAGE_BLOCK,"Data"),"storage block index");
    Require(block!=GL_INVALID_INDEX,"storage block present");
    GLint resources=0;
    native_interface(program,GL_SHADER_STORAGE_BLOCK,GL_ACTIVE_RESOURCES,&resources);
    f.Call("glGetProgramInterfaceiv",{program,GL_SHADER_STORAGE_BLOCK,GL_ACTIVE_RESOURCES,out});
    Equal(f.Word(out),static_cast<std::uint32_t>(resources),"interface count");
    f.Error(GL_NO_ERROR,"resource queries");

    const std::array<GLenum,3> props{GL_BUFFER_BINDING,GL_NUM_ACTIVE_VARIABLES,GL_ACTIVE_VARIABLES};
    const auto guest_props=f.Alloc(sizeof(props));
    f.Write(guest_props,props.data(),sizeof(props));
    std::array<std::uint8_t,64> guard{}; guard.fill(0xa5);
    for (const std::uint64_t capacity:{8U,1U}) {
        std::array<GLint,8> expected{}; GLsizei written=0;
        native_props(program,GL_SHADER_STORAGE_BLOCK,block,3,props.data(),
                     static_cast<GLsizei>(capacity),&written,expected.data());
        Require(glGetError()==GL_NO_ERROR && written>=0 && std::size_t(written)<=capacity,
                "native bounded resource query");
        f.Write(out,guard.data(),guard.size()); f.Write(len,guard.data(),8);
        f.Call("glGetProgramResourceiv",{program,GL_SHADER_STORAGE_BLOCK,block,3,
                                        guest_props,capacity,len,out});
        Equal(f.Word(len),static_cast<std::uint32_t>(written),"resource result length");
        for (GLsizei i=0;i<written;++i)
            Equal(f.Word(out+4*std::size_t(i)),static_cast<std::uint32_t>(expected[i]),
                  "resource property word");
        Equal(f.Word(out+4*std::size_t(written)),0xa5a5a5a5U,"result tail unchanged");
        Equal(f.Word(len+4),0xa5a5a5a5U,"length tail unchanged");
        f.Error(GL_NO_ERROR,"resource properties");
    }
    f.Write(out,guard.data(),guard.size()); f.Write(len,guard.data(),8);
    std::array<GLchar,3> expected_name{}; GLsizei written=0;
    native_name(program,GL_SHADER_STORAGE_BLOCK,block,3,&written,expected_name.data());
    f.Call("glGetProgramResourceName",{program,GL_SHADER_STORAGE_BLOCK,block,3,len,out});
    Equal(f.Word(len),static_cast<std::uint32_t>(written),"truncated name length");
    std::array<std::uint8_t,4> returned{};
    f.Read(out,returned.data(),returned.size());
    for (std::size_t i=0;i<3;++i)
        Equal(returned[i],static_cast<std::uint8_t>(expected_name[i]),"truncated name");
    Equal(returned[3],std::uint8_t{0xa5},"name tail unchanged");
    f.Error(GL_NO_ERROR,"resource name");
    f.Write(out,guard.data(),guard.size());
    Require(!f.Invoke("glGetProgramResourceiv",{program,GL_SHADER_STORAGE_BLOCK,block,3,1,4,len,out}),
            "unreadable guest property pointer must fail");
    Equal(f.Word(out),0xa5a5a5a5U,"invalid property pointer preserves output");
    f.Error(GL_NO_ERROR,"guest memory failure not ordinary GL error");
    f.Call("glGetProgramResourceiv",{program,GL_SHADER_STORAGE_BLOCK,block,3,guest_props,
                                    UINT64_MAX,len,out});
    f.Error(GL_INVALID_VALUE,"negative resource capacity");

    auto words=[&](const std::array<std::uint32_t,4>& expected) {
        f.Call("glBindBuffer",{GL_SHADER_STORAGE_BUFFER,ssbo});
        const auto map=f.Call("glMapBufferRange",{GL_SHADER_STORAGE_BUFFER,0,16,GL_MAP_READ_BIT});
        Require(map!=0,"map driver compute storage");
        std::array<std::uint32_t,4> result{};
        f.Read(map,result.data(),sizeof(result));
        Require(result==expected,"actual compute SSBO contents");
        Equal(f.Call("glUnmapBuffer",{GL_SHADER_STORAGE_BUFFER}),std::uint64_t{1},"SSBO unmap");
    };
    f.Call("glUniform1ui",{static_cast<std::uint64_t>(loc),7});
    f.Call("glDispatchCompute",{4,1,1});f.Call("glMemoryBarrier",{GL_ALL_BARRIER_BITS});
    f.Error(GL_NO_ERROR,"direct compute"); words({7,10,13,16});

    const GLuint framebuffer=gen("glGenFramebuffers");
    f.Call("glBindFramebuffer",{GL_FRAMEBUFFER,framebuffer});
    f.Call("glFramebufferTexture2D",{GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,texture,0});
    Equal(f.Call("glCheckFramebufferStatus",{GL_FRAMEBUFFER}),
          std::uint64_t{GL_FRAMEBUFFER_COMPLETE},"image FBO complete");
    std::array<std::uint8_t,4> pixel{};
    glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,pixel.data());
    Require(pixel==std::array<std::uint8_t,4>{64,128,191,255},"actual compute image pixel");
    f.Call("glBindFramebuffer",{GL_FRAMEBUFFER,0});

    f.Call("glBindBuffer",{GL_SHADER_STORAGE_BUFFER,ssbo});
    f.Write(payload,zeros.data(),sizeof(zeros));
    f.Call("glBufferSubData",{GL_SHADER_STORAGE_BUFFER,0,sizeof(zeros),payload});
    const GLuint indirect=gen("glGenBuffers");
    f.Call("glBindBuffer",{GL_DISPATCH_INDIRECT_BUFFER,indirect});
    constexpr std::uint32_t groups[]{99,99,2,1,1}; // real group counts begin at offset 8
    f.Write(payload,groups,sizeof(groups));
    f.Call("glBufferData",{GL_DISPATCH_INDIRECT_BUFFER,sizeof(groups),payload,GL_DYNAMIC_DRAW});
    f.Call("glUniform1ui",{static_cast<std::uint64_t>(loc),21});
    f.Call("glDispatchComputeIndirect",{8});f.Call("glMemoryBarrier",{GL_ALL_BARRIER_BITS});
    f.Error(GL_NO_ERROR,"indirect compute"); words({21,24,0,0});
    f.Call("glDispatchComputeIndirect",{UINT64_MAX});f.Error(GL_INVALID_VALUE,"negative offset");
    f.Call("glDispatchComputeIndirect",{2});f.Error(GL_INVALID_VALUE,"alignment");
    f.Call("glDispatchComputeIndirect",{12});f.Error(GL_INVALID_OPERATION,"indirect range");
    f.Call("glBindBuffer",{GL_DISPATCH_INDIRECT_BUFFER,0});
    f.Call("glDispatchComputeIndirect",{0});f.Error(GL_INVALID_OPERATION,"missing buffer");
    f.Call("glMemoryBarrierByRegion",{GL_SHADER_STORAGE_BARRIER_BIT});
    f.Error(GL_NO_ERROR,"region barrier");

    f.Call("glUseProgram",{0});f.Call("glDeleteShader",{shader});f.Call("glDeleteProgram",{program});
    Equal(f.gl.shader_count()+f.gl.program_count(),std::size_t{0},"shader/program cleanup");
    f.Write(out,&framebuffer,4);f.Call("glDeleteFramebuffers",{1,out});
    f.Write(out,&texture,4);f.Call("glDeleteTextures",{1,out});
    f.Write(out,&ssbo,4);f.Call("glDeleteBuffers",{1,out});
    f.Write(out,&indirect,4);f.Call("glDeleteBuffers",{1,out});
}
} // namespace

int main() {
    try {
        Fixture fixture;
        const auto out=fixture.Alloc(64),len=fixture.Alloc(8),payload=fixture.Alloc(64);
        const auto* version=reinterpret_cast<const char*>(glGetString(GL_VERSION));
        Require(version!=nullptr,"actual driver version");
        const std::string version_text(version); // own before EGL teardown
        const bool supported=SupportsCompute(version_text);
        for (auto name:kComputeNames) {
            Require(fixture.imports.ResolveCallable(name).has_value(),name);
            const auto arg=fixture.String(name);
            const auto resolved=fixture.Call("eglGetProcAddress",{arg});
            Equal(resolved!=0,supported,name);
            Require(fixture.heap.Release(arg,nullptr),"name allocation cleanup");
        }
        if (supported) CheckCompute(fixture,out,len,payload);
        else CheckUnsupported(fixture,out);
        fixture.Shutdown();
        std::cout<<"ARMR_GLES_COMPUTE="<<(supported?"driver-verified":"unsupported-profile-refusal-verified")
                 <<" profile="<<version_text<<"\n";
        return 0;
    } catch (const std::exception& e) {
        std::cerr<<"ARMR_GLES_COMPUTE=failure "<<e.what()<<"\n";
        return 1;
    }
}
