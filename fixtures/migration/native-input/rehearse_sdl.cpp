// Explicitly built test host; not linked into the normal executable. No global
// input injection. Only SDL events for this process's newly shown game window.
#include <SDL2/SDL.h>
#include "../../../native-runtime/win/aarch64/host_window.h"
#include <atomic>
#include <cassert>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>
#define main armr_normal_guest_main
#include "../../../native-runtime/win/aarch64/ctr_entry_probe.cpp"
#undef main
namespace {
std::atomic<Uint32> live_window{};

}
int main(int argc,char** argv){
    if(!std::getenv("SDL_VIDEODRIVER")||std::strcmp(std::getenv("SDL_VIDEODRIVER"),"offscreen")!=0){std::fputs("Touch rehearsal only runs in the explicitly offscreen app.\n",stderr);return 4;}
    isomr::host_window::ObserveNextCreated([](std::uint32_t id){live_window.store(id);});
    std::atomic<bool> done=false;
    std::thread fingers([&]{
        using namespace std::chrono_literals;
        while(!done && !live_window.load())std::this_thread::sleep_for(5ms);
        const auto wid=live_window.load();
        auto sleep=[&](unsigned count){for(unsigned i=0;i<count&&!done;++i)std::this_thread::sleep_for(10ms);};
        auto sample=[&](Uint32 kind,Sint64 finger,float x,float y,float pressure){
            SDL_Event e{};e.tfinger.timestamp=SDL_GetTicks();e.type=kind;e.tfinger.windowID=wid;e.tfinger.touchId=412;
            e.tfinger.fingerId=finger;e.tfinger.x=x;e.tfinger.y=y;e.tfinger.pressure=pressure;
            return e;
        };
        auto finger=[&](Uint32 kind,Sint64 id,float x,float y,float pressure){
            if(done)return;auto e=sample(kind,id,x,y,pressure);
            if(SDL_PushEvent(&e)!=1)std::fprintf(stderr,"SDL finger rehearsal failed: %s\n",SDL_GetError());
        };
        sleep(75); if(done)return;
        // An OS may report historical events as one batch after the game stalls.
        SDL_Event pair[2]{sample(SDL_FINGERDOWN,900000001,.25f,.5f,.35f),{}};
        sleep(12); if(done)return;
        pair[1]=sample(SDL_FINGERDOWN,80000000002,.75f,.5f,.85f);
        const auto dt=pair[1].tfinger.timestamp-pair[0].tfinger.timestamp;
        if(SDL_PeepEvents(pair,2,SDL_ADDEVENT,0,0)!=2){std::fputs("Could not queue the local contact pair\n",stderr);return;}
        std::fprintf(stderr,"ARMR_CONTACT_REHEARSAL: paired observation spacing=%u ms\n",dt);
        sleep(12);
        finger(SDL_FINGERMOTION,900000001,.26f,.5f,.40f);
        finger(SDL_FINGERMOTION,80000000002,.74f,.5f,.82f);
        finger(SDL_FINGERMOTION,900000001,.25f,.5f,.45f);
        finger(SDL_FINGERMOTION,80000000002,.75f,.5f,.80f);
        std::fprintf(stderr,"ARMR_CONTACT_REHEARSAL: two local SDL fingers held\n");
        sleep(290);
        finger(SDL_FINGERUP,900000001,.25f,.5f,0);
        sleep(10);finger(SDL_FINGERMOTION,80000000002,.50f,.25f,.60f);
        sleep(10);finger(SDL_FINGERDOWN,42,.125f,.125f,.25f);
        sleep(10);finger(SDL_FINGERUP,80000000002,.50f,.25f,0);
        sleep(10);finger(SDL_FINGERUP,42,.125f,.125f,0);
        sleep(10);finger(SDL_FINGERDOWN,5,.2f,.2f,.5f);
        sleep(5);finger(SDL_FINGERDOWN,6,.3f,.3f,.5f);
        sleep(8); if(done)return;
        SDL_Event e{};e.type=SDL_WINDOWEVENT;e.window.windowID=wid;e.window.event=SDL_WINDOWEVENT_FOCUS_LOST;SDL_PushEvent(&e);
        sleep(8);if(done)return;e.window.event=SDL_WINDOWEVENT_FOCUS_GAINED;SDL_PushEvent(&e);
    });
    int result=armr_normal_guest_main(argc,argv);
    done=true;fingers.join();isomr::host_window::ObserveNextCreated(nullptr);
    return result;
}
