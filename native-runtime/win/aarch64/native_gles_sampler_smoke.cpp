// Real software EGL sampler filter/ABI observation, without a visible display.
#include "native_gles.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "import_registry.h"
#include <GLES3/gl32.h>
#include <bit>
#include <thread>
#include <exception>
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


constexpr const char* kSamplerNames[]={
    "glGenSamplers","glDeleteSamplers","glBindSampler","glIsSampler",
    "glSamplerParameteri","glSamplerParameterf","glSamplerParameteriv",
    "glSamplerParameterfv","glGetSamplerParameteriv","glGetSamplerParameterfv",
    "glSamplerParameterIiv","glSamplerParameterIuiv","glGetSamplerParameterIiv",
    "glGetSamplerParameterIuiv"
};
int Minor(std::string_view v) {
    constexpr std::string_view prefix="OpenGL ES ";
    if (!v.starts_with(prefix)) return -1;
    v.remove_prefix(prefix.size());
    if (v.size()<3 || v[1]!='.') return -1;
    if (v[0]=='3') return v[2]-'0';
    return (v[0]>='4'&&v[0]<='9')?9:-1;
}
using Pixel=std::array<std::uint8_t,4>;
Pixel Draw(Fixture& f) {
    f.Call("glDrawArrays",{GL_TRIANGLES,0,3});
    f.Error(GL_NO_ERROR,"actual sampler draw");
    Pixel p{};
    glReadPixels(0,0,1,1,GL_RGBA,GL_UNSIGNED_BYTE,p.data());
    Require(glGetError()==GL_NO_ERROR,"actual output pixel read");
    return p;
}
void SetFloat(Fixture& f,GLuint name,GLenum pname,float value) {
    Aarch64ImportRegistry::Registers r{};
    r[0]=name;r[1]=pname;
    r[2]=std::bit_cast<std::uint32_t>(9.0f); // undefined integer register poison
    r.vector[0][0]=std::bit_cast<std::uint32_t>(value);
    Require(f.imports.Dispatch("glSamplerParameterf",&r,&f.error),f.error);
}
void Check(Fixture& f,int minor,std::uint64_t out,std::uint64_t buf) {
    constexpr std::uint32_t guard=0x9e3779b9;
    const std::array<std::uint32_t,5> guards{guard,guard,guard,guard,guard};
    f.Write(out,guards.data(),sizeof(guards));
    if (minor<0) {
        f.Call("glGenSamplers",{1,out});f.Error(GL_INVALID_OPERATION,"unsupported gen");
        Equal(f.Word(out),guard,"unsupported generation untouched");
        Equal(f.Call("glIsSampler",{1}),std::uint64_t{0},"unsupported predicate");
        f.Error(GL_INVALID_OPERATION,"unsupported predicate error");
        return;
    }
    f.Call("glGenSamplers",{2,out});f.Error(GL_NO_ERROR,"generation");
    const GLuint shared=f.Word(out), second=f.Word(out+4);
    Require(shared&&second&&shared!=second,"unique names");
    Equal(f.Word(out+8),guard,"generation exact extent");
    Equal(f.Call("glIsSampler",{shared}),std::uint64_t{1},"actual sampler predicate");
    // A failed output probe must not create a guest name; a valid zero-count
    // operation may use NULL, but a real output cannot.
    Require(!f.Invoke("glGenSamplers",{1,1}),"invalid generation output must fail");
    f.Call("glGenSamplers",{0,0});f.Error(GL_NO_ERROR,"zero generation");
    f.Call("glGenSamplers",{UINT64_MAX,0});f.Error(GL_INVALID_VALUE,"negative generation");

    f.Call("glSamplerParameteri",{shared,GL_TEXTURE_MIN_FILTER,GL_LINEAR});
    std::uint32_t linear=GL_LINEAR;
    f.Write(buf,&linear,4);
    f.Call("glSamplerParameteriv",{shared,GL_TEXTURE_MAG_FILTER,buf});
    SetFloat(f,shared,GL_TEXTURE_MIN_LOD,-1.25f);
    f.Error(GL_NO_ERROR,"typed sampler sets");
    f.Write(out,guards.data(),sizeof(guards));
    f.Call("glGetSamplerParameterfv",{shared,GL_TEXTURE_MIN_LOD,out});
    Equal(f.Word(out),std::bit_cast<std::uint32_t>(-1.25f),"V0 float exact");
    for (unsigned i=1;i<5;++i) Equal(f.Word(out+i*4),guard,"scalar query canary");
    const float maxlod=5.5f;
    f.Write(buf,&maxlod,4);
    f.Call("glSamplerParameterfv",{shared,GL_TEXTURE_MAX_LOD,buf});
    f.Call("glGetSamplerParameterfv",{shared,GL_TEXTURE_MAX_LOD,out});
    Equal(f.Word(out),std::bit_cast<std::uint32_t>(maxlod),"float vector scalar value");
    f.Call("glGetSamplerParameteriv",{shared,GL_TEXTURE_MAG_FILTER,out});
    Equal(f.Word(out),static_cast<std::uint32_t>(GL_LINEAR),"int vector scalar value");
    Equal(f.Word(out+4),guard,"int scalar canary");
    Require(!f.Invoke("glGetSamplerParameteriv",{shared,GL_TEXTURE_MAG_FILTER,1}),"invalid query memory");
    Require(!f.Invoke("glSamplerParameteriv",{shared,GL_TEXTURE_MAG_FILTER,1}),"invalid set memory");
    f.Call("glSamplerParameteri",{shared,0xdead,0});f.Error(GL_INVALID_ENUM,"invalid pname");
    f.Call("glSamplerParameteri",{shared,GL_TEXTURE_MAG_FILTER,GL_LINEAR_MIPMAP_LINEAR});
    f.Error(GL_INVALID_ENUM,"actual invalid magnification filter");
    f.Call("glGetSamplerParameteriv",{shared,GL_TEXTURE_MAG_FILTER,out});
    Equal(f.Word(out),static_cast<std::uint32_t>(GL_LINEAR),"invalid value did not alter filter");
    GLint units=0;glGetIntegerv(GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS,&units);
    Require(units>0,"real texture unit count");
    f.Call("glBindSampler",{static_cast<std::uint64_t>(units),shared});
    f.Error(GL_INVALID_VALUE,"actual invalid unit");

    // Unowned real host names are excluded from guest resource operations.
    GLuint host=0;glGenSamplers(1,&host);Require(host&&glIsSampler(host),"actual foreign sampler");
    Equal(f.Call("glIsSampler",{host}),std::uint64_t{0},"foreign name hidden");
    f.Call("glBindSampler",{0,host});f.Error(GL_INVALID_OPERATION,"foreign bind rejected");
    f.Write(buf,&host,4);f.Call("glDeleteSamplers",{1,buf});
    Require(glIsSampler(host),"foreign native object not deleted");
    glDeleteSamplers(1,&host);

    if(minor>=2) {
        constexpr std::array<GLint,4> signed_color{-1,7919,-1234567,123456789};
        constexpr std::array<GLuint,4> unsigned_color{0,17,0x80000000u,0xffffffffu};
        constexpr std::array<GLfloat,4> float_color{.125f,.25f,.75f,1.0f};
        auto border=[&](const char* set,const char* get,const auto& value) {
            f.Write(buf,value.data(),16);f.Write(out,guards.data(),sizeof(guards));
            f.Call(set,{shared,GL_TEXTURE_BORDER_COLOR,buf});
            f.Call(get,{shared,GL_TEXTURE_BORDER_COLOR,out});f.Error(GL_NO_ERROR,"real border color");
            auto observed=value;f.Read(out,observed.data(),16);
            Require(observed==value,"exact typed border vector");
            Equal(f.Word(out+16),guard,"border output canary");
        };
        border("glSamplerParameterIiv","glGetSamplerParameterIiv",signed_color);
        border("glSamplerParameterIuiv","glGetSamplerParameterIuiv",unsigned_color);
        border("glSamplerParameterfv","glGetSamplerParameterfv",float_color);
    } else {
        f.Write(out,guards.data(),sizeof(guards));
        f.Call("glGetSamplerParameterIiv",{shared,GL_TEXTURE_BORDER_COLOR,out});
        f.Error(GL_INVALID_OPERATION,"ES3.0/3.1 integer border unsupported");
        Equal(f.Word(out),guard,"unsupported output untouched");
    }

    // Owned 2x1 red/blue texture, sampled at x=.375. Nearest is pure red;
    // linear filter yields 75% red and 25% blue. The pixels are produced
    // by a real shader using sampler state applied through the guest imports.
    f.Call("glGenTextures",{1,out});const GLuint texture=f.Word(out);
    f.Call("glBindTexture",{GL_TEXTURE_2D,texture});
    std::array<std::uint8_t,8> colors{255,0,0,255,0,0,255,255};
    glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,2,1,0,GL_RGBA,GL_UNSIGNED_BYTE,colors.data());
    f.Call("glTexParameteri",{GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST});
    f.Call("glTexParameteri",{GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST});
    auto shader=[&](GLenum type,const char* source) {
        const auto s=f.Call("glCreateShader",{type});
        const auto text=f.String(source),a=f.Alloc(8);f.Write(a,&text,8);
        f.Call("glShaderSource",{s,1,a,0});f.Call("glCompileShader",{s});
        GLint ok=0;glGetShaderiv(static_cast<GLuint>(s),GL_COMPILE_STATUS,&ok);
        Require(ok==GL_TRUE,"real shader compilation");
        return s;
    };
    const auto vs=shader(GL_VERTEX_SHADER,R"(#version 300 es
void main() {
    vec2 p=vec2(float((gl_VertexID<<1)&2),float(gl_VertexID&2));
    gl_Position=vec4(p*2.0-1.0,0.0,1.0);
})");
    const auto fs=shader(GL_FRAGMENT_SHADER,R"(#version 300 es
precision highp float;
uniform sampler2D image;
out vec4 color;
void main(){color=texture(image,vec2(.375,.5));})");
    const auto program=f.Call("glCreateProgram",{});
    f.Call("glAttachShader",{program,vs});f.Call("glAttachShader",{program,fs});
    f.Call("glLinkProgram",{program});
    GLint ok=0;glGetProgramiv(static_cast<GLuint>(program),GL_LINK_STATUS,&ok);
    Require(ok==GL_TRUE,"real program link");
    f.Call("glUseProgram",{program});
    f.Call("glBindSampler",{0,0});
    const auto nearest=Draw(f);
    Require(nearest==Pixel{255,0,0,255},"nearest actual pixel");
    f.Call("glBindSampler",{0,shared});
    const auto linear_pixel=Draw(f);
    Require(linear_pixel[0]>=190&&linear_pixel[0]<=192&&linear_pixel[1]==0&&
            linear_pixel[2]>=63&&linear_pixel[2]<=65&&linear_pixel[3]==255,"linear actual pixel");
    // Independent real shared EGL context: names transfer, unit binding
    // state does not. Its deletion retires the guest name immediately, but
    // drivers decide how long another context's existing binding survives.
    const auto display=f.Call("eglGetDisplay",{0});
    constexpr EGLint choice[]={EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_NONE};
    f.Write(buf,choice,sizeof(choice));
    Require(f.Call("eglChooseConfig",{display,buf,out,1,out+8})==EGL_TRUE,"real config selection");
    std::uint64_t config=0; f.Read(out,&config,sizeof(config));
    constexpr EGLint attr[]={EGL_CONTEXT_CLIENT_VERSION,3,EGL_NONE};
    f.Write(buf,attr,sizeof(attr));
    const auto worker=f.Call("eglCreateContext",{display,config,0,buf});
    constexpr EGLint dimensions[]={EGL_WIDTH,64,EGL_HEIGHT,64,EGL_NONE};
    f.Write(buf,dimensions,sizeof(dimensions));
    const auto surface=f.Call("eglCreatePbufferSurface",{display,config,buf});
    Require(worker!=0&&surface!=0,"real shared context creation");
    std::exception_ptr worker_error;
    std::thread thread([&]{
        try{
            Equal(f.Call("eglMakeCurrent",{display,surface,surface,worker}),std::uint64_t{EGL_TRUE},"worker bind");
            GLint binding=-1;glGetIntegerv(GL_SAMPLER_BINDING,&binding);
            Equal(binding,0,"worker starts unbound");
            Equal(f.Call("glIsSampler",{shared}),std::uint64_t{1},"shared guest name");
            f.Call("glBindSampler",{0,second});
            glGetIntegerv(GL_SAMPLER_BINDING,&binding);Equal(binding,static_cast<GLint>(second),"worker independent binding");
            f.Write(buf,&shared,4);f.Call("glDeleteSamplers",{1,buf});
            Equal(f.Call("glIsSampler",{shared}),std::uint64_t{0},"deleted name retired");
            f.Call("glBindSampler",{0,0});
            Equal(f.Call("eglMakeCurrent",{display,0,0,0}),std::uint64_t{EGL_TRUE},"worker unbind");
            f.Call("eglDestroyContext",{display,worker});f.Call("eglDestroySurface",{display,surface});
        }catch(...){worker_error=std::current_exception();}
    });
    thread.join();if(worker_error)std::rethrow_exception(worker_error);
    GLint owner_binding=-1;glGetIntegerv(GL_SAMPLER_BINDING,&owner_binding);
    Require(owner_binding==0||owner_binding==static_cast<GLint>(shared),"worker binding never leaked to owner");
    Equal(f.Call("glIsSampler",{shared}),std::uint64_t{0},"deleted shared guest name absent");
    const auto after=Draw(f);
    Require(after==(owner_binding==0?nearest:linear_pixel),"driver retained or detached old binding consistently");
    f.Call("glBindSampler",{0,0});
    Require(Draw(f)==nearest,"unbinding restores actual texture filter");
    f.Write(buf,&second,4);f.Call("glDeleteSamplers",{1,buf});
    Equal(f.Call("glIsSampler",{second}),std::uint64_t{0},"second sampler retired");
    f.Call("glBindSampler",{0,second});f.Error(GL_INVALID_OPERATION,"deleted name cannot rebind");
    f.Call("glUseProgram",{0});f.Call("glDeleteShader",{vs});f.Call("glDeleteShader",{fs});f.Call("glDeleteProgram",{program});
    f.Write(buf,&texture,4);f.Call("glDeleteTextures",{1,buf});
    std::cout<<"nearest="<<int(nearest[0])<<","<<int(nearest[1])<<","<<int(nearest[2])<<","<<int(nearest[3])
             <<" linear="<<int(linear_pixel[0])<<","<<int(linear_pixel[1])<<","<<int(linear_pixel[2])<<","<<int(linear_pixel[3])
             <<" owner_binding_after_worker_delete="<<owner_binding<<"\n";
}
} // namespace
int main() {
    try {
        Fixture f;
        const auto out=f.Alloc(64),buf=f.Alloc(64);
        const auto* native=reinterpret_cast<const char*>(glGetString(GL_VERSION));
        Require(native!=nullptr,"actual GL version");
        const std::string version(native);
        const int minor=Minor(version);
        for (unsigned i=0;i<std::size(kSamplerNames);++i) {
            auto name=kSamplerNames[i];Require(f.imports.ResolveCallable(name).has_value(),name);
            const auto arg=f.String(name);
            Equal(f.Call("eglGetProcAddress",{arg})!=0,minor>=(i<10?0:2),name);
            Require(f.heap.Release(arg,nullptr),"name allocation cleanup");
        }
        Check(f,minor,out,buf);f.Shutdown();
        std::cout<<"ARMR_GLES_SAMPLER="<<(minor>=0?"driver-verified":"unsupported-profile-refusal-verified")
                 <<" profile="<<version<<"\n";return 0;
    }catch(const std::exception& e){std::cerr<<"ARMR_GLES_SAMPLER=failure "<<e.what()<<"\n";return 1;}
}
