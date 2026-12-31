// Optional Linux host oracle for ARMR's *explicit* profile-driven JNI loading.
// The separate Android APK itself exercises the direct NativeActivity route.
#include "aarch64_profile_runtime.h"
#include <cstdio>
#include <filesystem>
int main(int argc,char** argv) {
    if(argc!=2)return 64;
    isomr::Aarch64ProfileRuntimeConfig config;
    config.host_dependencies={"libandroid.so","libc.so","libdl.so","liblog.so","libm.so"};
    config.fail_closed_unimplemented_imports=true;
    isomr::Aarch64ProfileRuntime p(std::move(config));
    std::string why; std::uint64_t version=0;
    if(!p.Load(std::filesystem::path(argv[1]).wstring(),&why)){std::fprintf(stderr,"load: %s\n",why.c_str());return 3;}
    if(!p.CallDependencyJniOnLoads(&why)){std::fprintf(stderr,"dependency: %s\n",why.c_str());return 7;}
    if(!p.RunInitializers(&why)){std::fprintf(stderr,"init: %s\n",why.c_str());return 4;}
    if(!p.CallJniOnLoad(&version,&why)){std::fprintf(stderr,"root: %s\n",why.c_str());return 5;}
    if(!p.Shutdown(&why)){std::fprintf(stderr,"shutdown: %s\n",why.c_str());return 6;}
    std::printf("root_version=%08x shutdown=ok\n",static_cast<unsigned>(version)); return 0;
}
