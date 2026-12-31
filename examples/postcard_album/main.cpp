// Original small Android photo album. Decode through Android's public NDK,
// directly into its real window buffer. Tap to turn the page; otherwise the
// two postcards alternate slowly for a kiosk-style presentation.
#include <android/asset_manager.h>
#include <android/bitmap.h>
#include <android/imagedecoder.h>
#include <android/log.h>
#include <android/input.h>
#include <android/native_window.h>
#include <android_native_app_glue.h>
#include <cstring>
#include <time.h>
namespace {
constexpr int W=96,H=54; const char* cards[]={"harbor.jpg","nocturne.jpg"};
struct Album {android_app* app;int index=0;bool ready=false,dirty=true,failed=false;long long next=0;};
long long millis(){timespec t{};clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1000LL+t.tv_nsec/1000000;}
void fail(Album& a,const char* op,int rc){
 if(!a.failed)__android_log_print(ANDROID_LOG_ERROR,"ALBUM","%s failed: %d",op,rc);
 a.failed=true;ANativeActivity_finish(a.app->activity);
}
void paint(Album& a){
 AAsset* asset=AAssetManager_open(a.app->activity->assetManager,cards[a.index],AASSET_MODE_RANDOM);
 if(!asset){fail(a,"asset",-1);return;}
 AImageDecoder* dec=nullptr;int rc=AImageDecoder_createFromAAsset(asset,&dec);
 if(rc!=0||!dec){AAsset_close(asset);fail(a,"JPEG decoder",rc);return;}
 auto* h=AImageDecoder_getHeaderInfo(dec);
 auto* mime=h?AImageDecoderHeaderInfo_getMimeType(h):nullptr;
 bool ok=mime&&!std::strcmp(mime,"image/jpeg")&&AImageDecoderHeaderInfo_getWidth(h)==W&&AImageDecoderHeaderInfo_getHeight(h)==H;
 rc=ok?AImageDecoder_setAndroidBitmapFormat(dec,ANDROID_BITMAP_FORMAT_RGB_565):-1;
 bool posted=false;
 if(rc==0&&AImageDecoder_getMinimumStride(dec)==W*2){
   ANativeWindow_Buffer b{};rc=ANativeWindow_lock(a.app->window,&b,nullptr);
   if(rc==0){
     rc=(b.bits&&b.format==WINDOW_FORMAT_RGB_565&&b.width==W&&b.height==H&&b.stride>=W)?
       AImageDecoder_decodeImage(dec,b.bits,b.stride*2,(H-1)*b.stride*2+W*2):-1;
     int r=ANativeWindow_unlockAndPost(a.app->window);posted=rc==0&&r==0;
   }
 }
 AImageDecoder_delete(dec);AAsset_close(asset);
 if(!posted){fail(a,"JPEG window output",rc);return;}
 a.dirty=false;a.next=millis()+1450;
 __android_log_print(ANDROID_LOG_INFO,"ALBUM","displayed %s as native RGB565",cards[a.index]);
}
void cmd(android_app* app,int32_t c){auto& a=*static_cast<Album*>(app->userData);
 if(c==APP_CMD_INIT_WINDOW&&app->window){if(ANativeWindow_setBuffersGeometry(app->window,W,H,WINDOW_FORMAT_RGB_565)!=0){fail(a,"window geometry",-1);return;}a.ready=a.dirty=true;}
 else if(c==APP_CMD_TERM_WINDOW)a.ready=false;
}
int32_t touch(android_app* app,AInputEvent* e){auto& a=*static_cast<Album*>(app->userData);
 if(AInputEvent_getType(e)==AINPUT_EVENT_TYPE_MOTION&&(AMotionEvent_getAction(e)&AMOTION_EVENT_ACTION_MASK)==AMOTION_EVENT_ACTION_DOWN){a.index^=1;a.dirty=true;return 1;}return 0;}
}
extern "C" void android_main(android_app* app){Album a{app};app->userData=&a;app->onAppCmd=cmd;app->onInputEvent=touch;
 while(!app->destroyRequested){
   android_poll_source* src=nullptr;const int id=ALooper_pollOnce(a.ready&&!a.failed?50:-1,nullptr,nullptr,reinterpret_cast<void**>(&src));
   if(id>=0&&src)src->process(app,src);
   if(a.ready&&!a.failed){if(!a.dirty&&millis()>=a.next){a.index^=1;a.dirty=true;}if(a.dirty)paint(a);}
 }
}
