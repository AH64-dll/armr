/* MIT. First-party synthetic NativeActivity; only explicitly granted immutable bytes. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef struct AAsset AAsset;
extern AAsset *AAssetManager_open(AAssetManager*,const char*,int);
extern int64_t AAsset_getLength64(AAsset*);
extern int64_t AAsset_getRemainingLength64(AAsset*);
extern int AAsset_read(AAsset*,void*,size_t);
extern int64_t AAsset_seek64(AAsset*,int64_t,int);
extern int64_t AAsset_getLength(AAsset*);
extern int64_t AAsset_getRemainingLength(AAsset*);
extern int64_t AAsset_seek(AAsset*,int64_t,int);
extern const void *AAsset_getBuffer(AAsset*);
extern void AAsset_close(AAsset*);
static void *save(ANativeActivity *a,size_t *n){
    *n=0;if((uintptr_t)a->instance!=1)return 0;uint8_t *p=malloc(1);if(!p)return 0;*p=0xad;*n=1;return p;
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *state,size_t count) {
    (void)state;(void)count;
    AAssetManager *m=a->assetManager;if(!m || AAssetManager_open(m,"not-granted",2)) return;
    AAsset *asset=AAssetManager_open(m,"original/palette",2);if(!asset)return;
    AAsset *alias=AAssetManager_open(m,"original/palette",2);
    if(!alias){AAsset_close(asset);return;}
    uint8_t b[3]={0,0,0}, c[1]={0};
    int good=AAsset_getLength64(asset)==4 && AAsset_getLength(alias)==4 &&
         AAsset_read(asset,b,3)==3 && b[0]==0 && b[1]==255 && b[2]==0xad &&
         AAsset_getRemainingLength64(asset)==1 && AAsset_getRemainingLength(alias)==4 &&
         AAsset_seek64(asset,-2,2)==2 && AAsset_seek(alias,2,0)==2 &&
         AAsset_getRemainingLength(alias)==2 && AAsset_read(alias,c,1)==1 && c[0]==0xad &&
         AAsset_read(asset,b,3)==2 && b[0]==0xad && b[1]==42 &&
         AAsset_getRemainingLength64(alias)==1 && AAsset_seek(alias,1,0)==1 &&
         AAsset_getRemainingLength(alias)==3 && AAsset_seek64(alias,2,2)==4 &&
         AAsset_getRemainingLength64(alias)==0 && AAsset_getRemainingLength64(asset)==0;
    const uint8_t *all=AAsset_getBuffer(asset);
    good=good && all && all[0]==0 && all[1]==255 && all[2]==0xad && all[3]==42;
    AAsset_close(alias);
    AAsset_close(asset);
    if(good){a->instance=(void *)(uintptr_t)1;a->callbacks->onSaveInstanceState=save;}
}
