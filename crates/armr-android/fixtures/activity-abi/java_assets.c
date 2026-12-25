/* MIT. First-party ARM64 Activity. Only exact local packaged assets. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *Table;
#define FN(type,obj,n) ((type)((*(const Table *)(obj))[n]))
typedef void*(*Find)(void*,const char*);
typedef void*(*ID)(void*,void*,const char*,const char*);
typedef void*(*Obj)(void*,void*,void*,...);
typedef void*(*ObjV)(void*,void*,void*,__builtin_va_list);
typedef void*(*ObjA)(void*,void*,void*,const void*);
typedef void*(*Ref)(void*,void*);
typedef unsigned char(*Both)(void*,void*,void*);
typedef void(*Del)(void*,void*);
typedef struct AAsset AAsset;
extern AAssetManager* AAssetManager_fromJava(void*,void*);
extern AAsset *AAssetManager_open(AAssetManager*,const char*,int);
extern int64_t AAsset_getLength64(AAsset*);
extern int AAsset_read(AAsset*,void*,size_t);
extern void AAsset_close(AAsset*);
static void* prior;
static uint8_t receipt[3];
static const uint8_t marker[]="ARMR-OWNED\0\x10\xff\n";
static const uint8_t scene[]="Original criterion: blue, orange, yellow, purple. اختبار\n";
static int read_known(AAssetManager*m,const char*name,const uint8_t*want,size_t n,uint8_t*out){
    AAsset*f=AAssetManager_open(m,name,2);if(!f)return 0;
    int ok=AAsset_getLength64(f)==(int64_t)n;uint8_t block[9];size_t used=0;
    while(ok&&used<n){size_t count=n-used<sizeof(block)?n-used:sizeof(block);
        ok=AAsset_read(f,block,count)==(int)count;for(size_t i=0;ok&&i<count;i++)ok=block[i]==want[used+i];used+=count;
    }
    if(ok)*out=want[n-2];AAsset_close(f);return ok;
}
static void* vcall(void*e,void*obj,void*id,...){
    __builtin_va_list ap;__builtin_va_start(ap,id);void*r=FN(ObjV,e,35)(e,obj,id,ap);__builtin_va_end(ap);return r;
}
static void* save(ANativeActivity*a,size_t*n){
    (void)a;uint8_t*b=malloc(3);*n=b?3:0;if(b)for(int i=0;i<3;i++)b[i]=receipt[i];return b;
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity*a,void*state,size_t len){
    void*e=(void*)a->env;void*act=FN(Ref,e,31)(e,a->clazz);
    void*ctx=FN(Find,e,6)(e,"android/content/Context");void*assetclass=FN(Find,e,6)(e,"android/content/res/AssetManager");
    if(!act||!ctx||!assetclass||!FN(Both,e,32)(e,a->clazz,ctx))return;
    if(FN(ID,e,33)(e,act,"getAssets","()Ljava/lang/Object;"))return;
    typedef void*(*Pending)(void*);typedef void(*Clear)(void*);
    void*ex=FN(Pending,e,15)(e);FN(Clear,e,17)(e);
    void*err=FN(Find,e,6)(e,"java/lang/NoSuchMethodError");
    if(!ex||!err||!FN(Both,e,32)(e,ex,err))return;
    const char*sig="()Landroid/content/res/AssetManager;";
    void*id=FN(ID,e,33)(e,act,"getAssets",sig);void*id2=FN(ID,e,33)(e,ctx,"getAssets",sig);
    if(!id||id2!=id)return;
    void*obj=FN(Obj,e,34)(e,a->clazz,id),*second=vcall(e,a->clazz,id),*third=FN(ObjA,e,36)(e,a->clazz,id,0);
    if(!obj||!second||!third||!FN(Both,e,24)(e,obj,second)||!FN(Both,e,24)(e,obj,third)||!FN(Both,e,32)(e,obj,assetclass))return;
    uint8_t mode=(len==1&&state)?*(const uint8_t*)state:0;
    if(mode==1){(void)AAssetManager_fromJava(e,a->clazz);return;}
    if(mode==2){(void)AAssetManager_fromJava((uint8_t*)e+8,obj);return;}
    if(mode==3){FN(Del,e,23)(e,third);(void)AAssetManager_fromJava(e,third);return;}
    if(mode==4){(void)FN(Obj,e,34)(e,obj,id);return;}
    if(mode==5){(void)AAssetManager_fromJava(e,(void*)a->assetManager);return;}
    if(mode==7){(void)AAssetManager_fromJava(e,prior);return;}
    AAssetManager*m=AAssetManager_fromJava(e,obj);
    if(!m||m!=a->assetManager||AAssetManager_open(m,"missing.txt",2))return;
    if(!read_known(m,"marker.bin",marker,sizeof(marker)-1,receipt)||!read_known(m,"notes/scene.txt",scene,sizeof(scene)-1,receipt+1))return;
    if(mode==6)prior=FN(Ref,e,21)(e,obj);
    receipt[2]=(sizeof(marker)-1)+(sizeof(scene)-1);a->callbacks->onSaveInstanceState=save;
}
