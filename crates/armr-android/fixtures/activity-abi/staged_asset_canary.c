/* MIT. Self-authored Android activity. Both inputs are from the staged APK. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef struct AAsset AAsset;
extern AAsset *AAssetManager_open(AAssetManager*,const char*,int);
extern int64_t AAsset_getLength64(AAsset*);
extern int64_t AAsset_getRemainingLength64(AAsset*);
extern int AAsset_read(AAsset*,void*,size_t);
extern int64_t AAsset_seek64(AAsset*,int64_t,int);
extern const void *AAsset_getBuffer(AAsset*);
extern void AAsset_close(AAsset*);
static const uint8_t marker[]="ARMR-OWNED\0\x10\xff\n";
static const uint8_t scene[]="Original criterion: blue, orange, yellow, purple. اختبار\n";
static uint8_t receipt[3];
static int check(AAssetManager *m,const char *name,const uint8_t *want,size_t n,uint8_t *sample) {
    AAsset *x=AAssetManager_open(m,name,2); if(!x) return 0;
    int good=AAsset_getLength64(x)==(int64_t)n;
    size_t i=0; uint8_t buf[7];
    while(good && i<n) {
        size_t chunk=n-i < sizeof(buf)? n-i:sizeof(buf);
        good=AAsset_read(x,buf,chunk)==(int)chunk;
        for(size_t j=0;good && j<chunk;j++) good=buf[j]==want[i+j];
        i+=chunk;
    }
    good=good && AAsset_getRemainingLength64(x)==0 && AAsset_read(x,buf,1)==0
       && AAsset_seek64(x,-2,2)==(int64_t)n-2 && AAsset_read(x,buf,2)==2;
    if(good){const uint8_t *all=AAsset_getBuffer(x); good=all && all[n-2]==buf[0] && all[n-1]==buf[1]; if(good)*sample=buf[0];}
    AAsset_close(x);return good;
}
static void *save(ANativeActivity *a,size_t *n){
    *n=0;if(!a->instance)return 0;uint8_t *p=malloc(sizeof(receipt));if(!p)return 0;
    for(size_t i=0;i<sizeof(receipt);i++) p[i]=receipt[i]; *n=sizeof(receipt);return p;
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *state,size_t count) {
    (void)state;(void)count; AAssetManager *m=a->assetManager;
    if(!m || AAssetManager_open(m,"missing.txt",2))return;
    if(!check(m,"marker.bin",marker,sizeof(marker)-1,receipt))return;
    if(!check(m,"notes/scene.txt",scene,sizeof(scene)-1,receipt+1))return;
    receipt[2]=(sizeof(marker)-1)+(sizeof(scene)-1);
    a->instance=(void *)(uintptr_t)1;a->callbacks->onSaveInstanceState=save;
}
