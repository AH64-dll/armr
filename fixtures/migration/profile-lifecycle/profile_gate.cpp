#include "bionic_runtime.h"
#include "aarch64_profile_runtime.h"
#include <condition_variable>
#include <cstdio>
#include <filesystem>
#include <mutex>
#include <thread>
int main(int argc,char** argv) {
    if(argc!=2)return 64;
    std::string error;
    isomr::Aarch64ProfileRuntimeConfig config;
    isomr::Aarch64ProfileRuntime profile(std::move(config));
    if(!profile.Load(std::filesystem::path(argv[1]).wstring(),&error) ||
       !profile.RunInitializers(&error)) {
        std::fprintf(stderr,"profile load failed: %s\n",error.c_str());
        return 65;
    }
    std::array<std::uint64_t,8> args{19,31};std::uint64_t value=0;
    if(!profile.CallExport("armr_qa_add7",args,&value,&error) || value!=57){
        std::fprintf(stderr,"baseline callable guest failed: %s\n",error.c_str());return 69;
    }
    auto& runtime=*profile.bionic();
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
    const bool first=profile.Shutdown(&error);
    const std::string first_error=error;
    {std::lock_guard lock(mutex);done=true;}
    changed.notify_all();secondary.join();
    if(!detached)return 67;
    error.clear();
    const bool wrong_mode=profile.Shutdown(&error,isomr::Aarch64ProfileShutdownMode::kGuestProcessExit);
    error.clear();
    const bool callback=profile.CallExport("armr_qa_add7",args,&value,&error);
    error.clear();
    const bool final=first ? true : profile.Shutdown(&error);
    const std::string final_error=error;
    error.clear();
    const bool late=runtime.thread_state().AttachCurrentThread(&error);
    if(late)runtime.thread_state().DetachCurrentThread(nullptr);
    std::printf("ARMR_EA_PROFILE foreign_attached=1 first_shutdown=%d first_error=%s final_shutdown=%d final_error=%s changed_mode=%d guest_callback=%d late_attachment=%d late_error=%s\n",
        first,first_error.c_str(),final,final_error.c_str(),wrong_mode,callback,late,error.c_str());
    return final?0:68;
}
