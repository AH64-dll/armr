// Host sample adapter only. The Rust native Activity owns Android identities,
// transitions, source flags, analog axes, and cancellation for a single pad.
#pragma once
#include "armr_live_activity.h"
#include <algorithm>
#include <chrono>
#include <iterator>
#include <cstdint>
#include <cstring>
#ifdef _WIN32
#include <windows.h>
#include <xinput.h>
#else
#include <SDL2/SDL.h>
#endif
namespace isomr::activity_host {
class DesktopGamepad{
public:
 DesktopGamepad()=default;
 DesktopGamepad(const DesktopGamepad&)=delete;
 ~DesktopGamepad(){
#ifdef _WIN32
  if(lib_)FreeLibrary(lib_);
#else
  if(pad_)SDL_GameControllerClose(pad_);
  if(initialized_)SDL_QuitSubSystem(SDL_INIT_GAMECONTROLLER);
#endif
 }
 void reset(){previous_={};}
 bool sample(bool active,bool virtual_only,ArmrLiveGamepad& out){
  out={};
  if(active)read(virtual_only,out);
  const bool change=out.connected!=previous_.connected||out.buttons!=previous_.buttons||
    !std::equal(std::begin(out.axes),std::end(out.axes),std::begin(previous_.axes));
  if(change)previous_=out;
  return change;
 }
private:
 using Clock=std::chrono::steady_clock;
 Clock::time_point scan_{};
 ArmrLiveGamepad previous_{};
#ifdef _WIN32
 HMODULE lib_=nullptr;using GetState=DWORD(WINAPI*)(DWORD,XINPUT_STATE*);GetState get_=nullptr;bool tried_=false;DWORD slot_=4;
 void read(bool virtual_only,ArmrLiveGamepad& r){
  if(virtual_only)return;
  if(!tried_){tried_=true;for(const auto* name:{L"xinput1_4.dll",L"xinput9_1_0.dll"}){
   lib_=LoadLibraryExW(name,nullptr,LOAD_LIBRARY_SEARCH_SYSTEM32);if(!lib_)continue;
   get_=reinterpret_cast<GetState>(GetProcAddress(lib_,"XInputGetState"));if(get_)break;
   FreeLibrary(lib_);lib_=nullptr;
  }}
  if(!get_)return;XINPUT_STATE state{};
  if(slot_>=4){auto now=Clock::now();if(now<scan_)return;scan_=now+std::chrono::seconds(1);
   for(DWORD i=0;i<4;++i){if(get_(i,&state)==ERROR_SUCCESS){slot_=i;break;}}
   if(slot_>=4)return;
  }else if(get_(slot_,&state)!=ERROR_SUCCESS){slot_=4;return;}
  auto& s=state.Gamepad;r.connected=1;
  constexpr WORD masks[15]={XINPUT_GAMEPAD_A,XINPUT_GAMEPAD_B,XINPUT_GAMEPAD_X,XINPUT_GAMEPAD_Y,XINPUT_GAMEPAD_BACK,0,XINPUT_GAMEPAD_START,XINPUT_GAMEPAD_LEFT_THUMB,XINPUT_GAMEPAD_RIGHT_THUMB,XINPUT_GAMEPAD_LEFT_SHOULDER,XINPUT_GAMEPAD_RIGHT_SHOULDER,XINPUT_GAMEPAD_DPAD_UP,XINPUT_GAMEPAD_DPAD_DOWN,XINPUT_GAMEPAD_DPAD_LEFT,XINPUT_GAMEPAD_DPAD_RIGHT};
  for(unsigned i=0;i<15;++i)if(s.wButtons&masks[i])r.buttons|=1u<<i;
  auto invert=[](short x)->int16_t{return x==-32768?32767:static_cast<int16_t>(-x);};
  r.axes[0]=s.sThumbLX;r.axes[1]=invert(s.sThumbLY);r.axes[2]=s.sThumbRX;r.axes[3]=invert(s.sThumbRY);
  r.axes[4]=s.bLeftTrigger*32767/255;r.axes[5]=s.bRightTrigger*32767/255;
 }
#else
 bool initialized_=false;SDL_GameController* pad_=nullptr;
 void read(bool virtual_only,ArmrLiveGamepad& r){
  if(pad_ && !SDL_GameControllerGetAttached(pad_)){SDL_GameControllerClose(pad_);pad_=nullptr;scan_={};return;}
  if(!pad_){
   auto now=Clock::now();if(now<scan_)return;scan_=now+std::chrono::seconds(1);
   if(!initialized_){if(SDL_InitSubSystem(SDL_INIT_GAMECONTROLLER)!=0)return;initialized_=true;}
   const int n=SDL_NumJoysticks();
   for(int i=0;i<n && i<128;++i){
    // Offscreen tests accept only explicitly attached SDL virtual devices.
    if(virtual_only && !SDL_JoystickIsVirtual(i))continue;
    if(SDL_IsGameController(i)&&(pad_=SDL_GameControllerOpen(i)))break;
   }
   if(!pad_)return;
  }
  r.connected=1;
  for(int i=0;i<15;++i)if(SDL_GameControllerGetButton(pad_,static_cast<SDL_GameControllerButton>(i)))r.buttons|=1u<<i;
  for(int i=0;i<6;++i)r.axes[i]=SDL_GameControllerGetAxis(pad_,static_cast<SDL_GameControllerAxis>(i));
 }
#endif
};
}
