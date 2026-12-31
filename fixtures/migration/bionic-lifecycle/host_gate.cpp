#include "bionic_runtime.h"
#include <condition_variable>
#include <cstdio>
#include <filesystem>
#include <mutex>
#include <thread>
int main(int argc,char** argv) {
    if(argc!=2)return 64;
    std::string error;
    isomr::BionicRuntime runtime(0x720000000000ULL,64U*1024U*1024U,
        0x690000000000ULL,{},{{"/app",std::filesystem::path(argv[1]).wstring(),true}},"/app");
    if(!runtime.Initialize(&error)){
        std::fprintf(stderr,"initialize failed: %s\n",error.c_str());return 65;
    }
    std::mutex mutex;std::condition_variable changed;
    bool ready=false,attached=false,done=false,detached=false;
    std::thread secondary([&] {
        std::string why;
        attached=runtime.thread_state().AttachCurrentThread(&why);
        {std::lock_guard lock(mutex);ready=true;}
        changed.notify_all();
        {std::unique_lock lock(mutex);changed.wait(lock,[&]{return done;});}
        // Idle raw storage is held while the runtime object itself stays live.
        // No guest code executes after an erroneous closure.
        if(attached)detached=runtime.thread_state().DetachCurrentThread(&why);
    });
    {std::unique_lock lock(mutex);changed.wait(lock,[&]{return ready;});}
    if(!attached) {
        {std::lock_guard lock(mutex);done=true;}
        changed.notify_all();secondary.join();return 66;
    }
    const bool first=runtime.Shutdown(&error);
    const std::string first_error=error;
    {std::lock_guard lock(mutex);done=true;}
    changed.notify_all();secondary.join();
    if(!detached)return 67;
    error.clear();
    const bool final=first ? true : runtime.Shutdown(&error);
    error.clear();
    const bool late=runtime.thread_state().AttachCurrentThread(&error);
    if(late)runtime.thread_state().DetachCurrentThread(nullptr);
    std::printf("ARMR_DZ_LIFECYCLE foreign_attached=1 first_shutdown=%d first_error=%s final_shutdown=%d late_attachment=%d late_error=%s\n",
        first,first_error.c_str(),final,late,error.c_str());
    return final?0:68;
}
