// One explicit SDL virtual game controller for a local offscreen test child.
// No hardware enumeration or external input injection.
#include <SDL2/SDL.h>
#include "../../../native-runtime/win/aarch64/host_window.h"
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>
#define main armr_regular_main
#include "../../../native-runtime/win/aarch64/ctr_entry_probe.cpp"
#undef main
namespace { std::atomic<bool> own_window{}; }
int main(int argc,char** argv){
 const char* d=std::getenv("SDL_VIDEODRIVER");if(!d||std::strcmp(d,"offscreen"))return 4;
 SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS,"1"); // this rehearsal owns its virtual input; an offscreen window never gets keyboard focus
 if(SDL_InitSubSystem(SDL_INIT_GAMECONTROLLER))return 4;
 SDL_VirtualJoystickDesc desc{};desc.version=SDL_VIRTUAL_JOYSTICK_DESC_VERSION;desc.type=SDL_JOYSTICK_TYPE_GAMECONTROLLER;
 desc.name="ARMR local virtual controller";desc.naxes=SDL_CONTROLLER_AXIS_MAX;desc.nbuttons=15;desc.button_mask=(1u<<15)-1;desc.axis_mask=(1u<<6)-1;
 int idx=SDL_JoystickAttachVirtualEx(&desc);if(idx<0||!SDL_IsGameController(idx))return 5;
 SDL_Joystick* js=SDL_JoystickOpen(idx);if(!js)return 6;
 // SDL's underlying virtual raw trigger axis runs -32768..32767.
 SDL_JoystickSetVirtualAxis(js,4,-32768);SDL_JoystickSetVirtualAxis(js,5,-32768);
 isomr::host_window::ObserveNextCreated([](std::uint32_t){own_window=true;});
 std::atomic<bool> done=false;
 std::thread input([&]{
  using namespace std::chrono_literals;
  auto wait=[&](int n){for(int i=0;i<n&&!done;++i)std::this_thread::sleep_for(10ms);};
  while(!done&&!own_window)std::this_thread::sleep_for(5ms);wait(130);if(done)return;
  SDL_JoystickSetVirtualAxis(js,0,-16384);SDL_JoystickSetVirtualAxis(js,1,24576);
  SDL_JoystickSetVirtualAxis(js,2,8192);SDL_JoystickSetVirtualAxis(js,3,-8192);
  SDL_JoystickSetVirtualAxis(js,4,0);SDL_JoystickSetVirtualAxis(js,5,32767);
  SDL_JoystickSetVirtualButton(js,0,1);SDL_JoystickSetVirtualButton(js,14,1);
  std::fputs("ARMR_PAD_REHEARSAL: local virtual A + right dpad + two sticks and two triggers\n",stderr);
  wait(310);if(done)return;
  SDL_JoystickDetachVirtual(idx); // deliberately disconnect with A and D-pad held
 });
 const int result=armr_regular_main(argc,argv);
 done=true;input.join();isomr::host_window::ObserveNextCreated(nullptr);
 SDL_JoystickClose(js);if(SDL_JoystickIsVirtual(idx))SDL_JoystickDetachVirtual(idx);
 SDL_QuitSubSystem(SDL_INIT_GAMECONTROLLER);return result;
}
