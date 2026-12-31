// ARMR-owned Android NativeActivity: a tiny interactive RGB565 tile panel.
// Stock native_app_glue runs the GL-free game loop on the guest's own worker.
// The canvas is deliberately odd-sized so row alignment and orientation matter.
#include <android/choreographer.h>
#include <android/input.h>
#include <android/log.h>
#include <android/native_window.h>
#include <android_native_app_glue.h>
#include <pthread.h>
#include <stdint.h>
#include <time.h>
#ifdef ARMR_CONTACT_PROBE
#include "../../fixtures/migration/native-input/contact_probe.hpp"
#endif
#ifdef ARMR_PARCEL_TILES
#include "../parcel_tiles/parcel_roundtrip.h"
#include "../parcel_tiles/values.h"
#ifdef ARMR_PARCEL_WIRE
#include "../parcel_tiles/wire_record.h"
#endif
#endif
namespace {
constexpr int W=9,H=7;
constexpr int64_t delay_ms=180;
int64_t now_ns(){timespec t{};clock_gettime(CLOCK_MONOTONIC,&t);return int64_t(t.tv_sec)*1000000000+t.tv_nsec;}
struct Scene {android_app* app; AChoreographer* choreo=nullptr; pthread_t owner{};int64_t posted=0,last=0;unsigned draws=0;bool queued=false,shown=false,flipped=false,failed=false;};
void fail(Scene& s,const char* why){if(!s.failed){s.failed=true;__android_log_print(ANDROID_LOG_ERROR,"PULSE","failed: %s",why);ANativeActivity_finish(s.app->activity);}}
void callback(int64_t t,void* data);
void schedule(Scene& s) {
  if(s.queued||!s.shown||s.failed)return;
  s.queued=true;s.posted=now_ns();AChoreographer_postFrameCallbackDelayed64(s.choreo,callback,&s,delay_ms);
}
void callback(int64_t t,void* data){
  auto& s=*static_cast<Scene*>(data);
  if(!s.queued){fail(s,"duplicate frame");return;}
  s.queued=false;if(!s.shown||s.failed)return;
  // Frame time belongs to CLOCK_MONOTONIC, not wall-clock; simulator ticks are not hardware vsync.
  const auto n=now_ns();if(pthread_self()!=s.owner||!ALooper_forThread()||
      n-s.posted<delay_ms*1000000||t<=0||t>n||t<=s.last){fail(s,"frame clock/thread/delay");return;}
  s.last=t;
  ANativeWindow_Buffer b{};ARect dirty{1,1,3,3};
  if(ANativeWindow_lock(s.app->window,&b,&dirty)<0){fail(s,"window lock");return;}
  if(b.width!=W||b.height!=H||b.stride<W||b.format!=WINDOW_FORMAT_RGB_565||!b.bits||
     dirty.left>1||dirty.top>1||dirty.right<3||dirty.bottom<3){fail(s,"window descriptor");return;}
  auto* px=static_cast<uint16_t*>(b.bits);
  for(int y=0;y<H;++y)for(int x=0;x<W;++x){
     // Corners: red, green / blue, yellow. Touch swaps the diagonal pairs.
     const unsigned q=(x>=W/2?1:0)|(y>=H/2?2:0);
     const uint16_t colors[]={0xf800,0x07e0,0x001f,0xffe0};
     px[y*b.stride+x]=x==4&&y==3?uint16_t(s.draws%2?0x07ff:0xf81f):colors[s.flipped?(q^3U):q];
  }
  if(ANativeWindow_unlockAndPost(s.app->window)<0){fail(s,"window post");return;}
  ++s.draws;if(s.draws<=4)__android_log_print(ANDROID_LOG_INFO,"PULSE","draw=%u delay_ms=%lld same_thread=1 size=%dx%d stride=%d format=%d",s.draws,(long long)((n-s.posted)/1000000),b.width,b.height,b.stride,b.format);
  schedule(s);
}
void cmd(android_app* app,int32_t c){auto& s=*static_cast<Scene*>(app->userData);
  if(c==APP_CMD_INIT_WINDOW&&app->window) {
    if(ANativeWindow_setBuffersGeometry(app->window,W,H,WINDOW_FORMAT_RGB_565)<0||
       ANativeWindow_getWidth(app->window)!=W||ANativeWindow_getHeight(app->window)!=H||
       ANativeWindow_getFormat(app->window)!=WINDOW_FORMAT_RGB_565) {fail(s,"RGB565 geometry unavailable");return;}
    s.shown=true;schedule(s);
  }else if(c==APP_CMD_TERM_WINDOW){s.shown=false;}
}
int32_t touch(android_app* app,AInputEvent* e){auto& s=*static_cast<Scene*>(app->userData);
#ifdef ARMR_CONTACT_PROBE
  log_contact_event(e);
#endif
  if(AInputEvent_getType(e)==AINPUT_EVENT_TYPE_MOTION&&(AMotionEvent_getAction(e)&AMOTION_EVENT_ACTION_MASK)==AMOTION_EVENT_ACTION_DOWN){s.flipped=!s.flipped;return 1;}return 0;
}
}
#ifdef ARMR_COOKIE_PROBE
#include "cookie_probe.hpp"
#endif
#ifdef ARMR_MEMORY_LEVEL
#include "memory_level.hpp"
#endif
#ifdef ARMR_DIRECTORY_SAVE
#include "../directory_save/level.hpp"
#endif
#ifdef ARMR_SQLITE_SAVE
#include "../sqlite_levels/level.hpp"
#endif
extern "C" void android_main(android_app* app){
#ifdef ARMR_COOKIE_PROBE
 if(!run_cookie_probe()){__android_log_print(ANDROID_LOG_ERROR,"COOKIE","validation failed");ANativeActivity_finish(app->activity);return;}
#endif
Scene s{};
#ifdef ARMR_DIRECTORY_SAVE
 if(!publish_chapter(app,s.flipped)){ANativeActivity_finish(app->activity);return;}
#endif
#ifdef ARMR_SQLITE_SAVE
 if(!sqlite_level(app,s.flipped)){ANativeActivity_finish(app->activity);return;}
#endif
#ifdef ARMR_MEMORY_LEVEL
 if(!load_memory_level(s.flipped)){__android_log_print(ANDROID_LOG_ERROR,"MEMLEVEL","failed to load in-memory level");ANativeActivity_finish(app->activity);return;}
#endif
 s.app=app;s.owner=pthread_self();s.choreo=AChoreographer_getInstance();
  #ifdef ARMR_PARCEL_TILES
  if(!records::unpack(&s.flipped)){fail(s,"NDK parcel values could not drive palette");return;}
  if(!parcel_roundtrip()){fail(s,"Android parcel roundtrip failed");return;}
#ifdef ARMR_PARCEL_WIRE
  if(!wire_record(app->activity->internalDataPath)){fail(s,"Android saved wire record failed");return;}
#endif
#endif
  if(!s.choreo){fail(s,"no worker choreographer");return;}
  app->userData=&s;app->onAppCmd=cmd;app->onInputEvent=touch;
  while(!app->destroyRequested){
    android_poll_source* src=nullptr;
    int id=ALooper_pollOnce(-1,nullptr,nullptr,reinterpret_cast<void**>(&src));
    if(id>=0&&src)src->process(app,src);
  }
  __android_log_print(ANDROID_LOG_INFO,"PULSE","exit draws=%u failed=%d",s.draws,s.failed?1:0);
}
