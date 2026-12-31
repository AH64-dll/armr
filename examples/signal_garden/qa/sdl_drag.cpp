// Private local QA only: linked only into the owned ARMR test host.
#include <SDL.h>
#include <cstdio>
#include <cstdlib>
extern "C" int __real_SDL_PollEvent(SDL_Event*);
extern "C" int __wrap_SDL_PollEvent(SDL_Event* next) {
 static bool done=false;
 if (!done && SDL_GetTicks()>750 && SDL_GetWindowFromID(1)) {
   done=true; int width=0,height=0;
   SDL_GetWindowSize(SDL_GetWindowFromID(1),&width,&height);
   auto push=[](SDL_Event& e) { if(SDL_PushEvent(&e)!=1) std::abort(); };
   SDL_Event down{};down.type=SDL_MOUSEBUTTONDOWN;down.button.windowID=1;down.button.button=SDL_BUTTON_LEFT;down.button.x=50;down.button.y=65;push(down);
   for(int i=0;i<21;++i) {
    SDL_Event move{};move.type=SDL_MOUSEMOTION;move.motion.windowID=1;move.motion.state=SDL_BUTTON_LMASK;
    move.motion.x=80+9*i;move.motion.y=90+3*i;push(move);
   }
   SDL_Event up=down;up.type=SDL_MOUSEBUTTONUP;up.button.x=260;up.button.y=150;push(up);
   std::fprintf(stderr,"ARMR_LOCAL_QA 21 drag samples client=%dx%d\n",width,height);
 }
 return __real_SDL_PollEvent(next);
}
