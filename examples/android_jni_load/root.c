#include <jni.h>
#include <android/native_activity.h>
#include <android/native_window.h>
#include <android/log.h>
extern int packet_library_marker(void);
extern void packet_activity_on_create(ANativeActivity*,void*,size_t);
static int entered;
JNIEXPORT jint JNI_OnLoad(JavaVM *vm, void *reserved) {
    (void)vm; (void)reserved; entered=1; return RETURN_VERSION;
}
static void unexpected_onload(ANativeActivity *a, ANativeWindow *w) {
    (void)a; ANativeWindow_Buffer b;
    if(ANativeWindow_setBuffersGeometry(w,16,12,1)||ANativeWindow_lock(w,&b,0))return;
    for(int y=0;y<b.height;y++)for(int x=0;x<b.width;x++)((uint32_t*)b.bits)[y*b.stride+x]=0xff0000ffu;
    ANativeWindow_unlockAndPost(w);
}
void ANativeActivity_onCreate(ANativeActivity *a,void *s,size_t n){
    int dependency=packet_library_marker();
    __android_log_print(4,"DirectEntry","root_hook=%d dependency_hook=%d",entered,dependency);
    if(!entered && !dependency)packet_activity_on_create(a,s,n);
    else {a->callbacks->onNativeWindowCreated=unexpected_onload;a->callbacks->onNativeWindowRedrawNeeded=unexpected_onload;}
}
