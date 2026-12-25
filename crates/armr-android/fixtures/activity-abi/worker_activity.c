/* MIT. Source-owned NativeActivity that launches actual attached guest
 * pthread work and copies real save bytes. 0xFD requests cancellation case. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *Table;
#define CALL(type,obj,n) ((type)((*(const Table *)(obj))[n]))
enum {V16=0x10006};
typedef int(*GetEnv)(void*,void**,int);
typedef int(*Attach)(void*,void**,const void*);
typedef int(*Detach)(void*);
typedef void*(*Find)(void*,const char*);
typedef void*(*Ref)(void*,void*);
typedef unsigned char(*Type)(void*,void*,void*);
extern int pthread_create(uintptr_t*,const void*,void*(*)(void*),void*);
extern int pthread_join(uintptr_t,void**);
extern int usleep(uint32_t);
static uintptr_t th;
static int ready,phase,mode;
static uint8_t counter;
static void* vmp;
static uint8_t*token;
static void* run(void* d){
    ANativeActivity*a=(ANativeActivity*)d;void*e=0;
    if(!a||a->vm!=vmp||CALL(GetEnv,vmp,6)(vmp,&e,V16)!=-2||e||CALL(Attach,vmp,4)(vmp,&e,0)||!e||e==a->env)return 0;
    void*c=CALL(Ref,e,31)(e,a->clazz),*expect=CALL(Find,e,6)(e,"android/app/NativeActivity");
    if(!c||!expect||!CALL(Type,e,24)(e,c,expect))return 0;
    __atomic_store_n(&ready,1,__ATOMIC_RELEASE);
    if(mode){for(;;){usleep(5000);}}
    if(CALL(Detach,vmp,5)(vmp))return 0;
    return (void*)(uintptr_t)0x41;
}
static void start(ANativeActivity*a){
    if(phase==1&&pthread_create(&th,0,run,a)==0){phase=2;
        for(uint32_t i=0;i<2000&&!__atomic_load_n(&ready,__ATOMIC_ACQUIRE);i++)usleep(1000);
    }
}
static void resumed(ANativeActivity*a){
    (void)a;void*r=0;if(phase==2&&!mode&&pthread_join(th,&r)==0&&(uintptr_t)r==0x41&&ready){th=0;phase=3;}
}
static void *save(ANativeActivity*a,size_t*n){
    (void)a;*n=0;if(phase!=3)return 0;
    uint8_t*b=malloc(3);if(!b)return 0;b[0]='W';b[1]='A';b[2]=counter;*n=3;return b;
}
static void destroyed(ANativeActivity*a){
    (void)a;if(phase==3&&!th&&token){free(token);token=0;phase=4;}
}
__attribute__((visibility("default"))) int JNI_OnLoad(void*vm,void*r){
    if(!vm||r)return -1;void*e=0;if(CALL(GetEnv,vm,6)(vm,&e,V16)||!e)return -1;vmp=vm;return V16;
}
__attribute__((visibility("default"))) void JNI_OnUnload(void*vm,void*r){
    void*e=0;
    if(r||vm!=vmp||phase!=4||token||th||CALL(GetEnv,vm,6)(vm,&e,V16)||!e)__builtin_trap();
    phase=5;
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity*a,void*s,size_t n){
    if(!a||vmp!=a->vm||!a->env||!a->clazz||!a->assetManager||phase)return;
    const uint8_t*b=(const uint8_t*)s;counter=1;
    if(n){if(!b)return;
        if(n==1&&b[0]==0xfd){mode=1;}
        else if(n==3&&b[0]=='W'&&b[1]=='A'&&b[2]==1){counter=2;}
        else{return;}
    }
    token=malloc(1);if(!token)return;phase=1;
    a->callbacks->onStart=start;a->callbacks->onResume=resumed;a->callbacks->onSaveInstanceState=save;a->callbacks->onDestroy=destroyed;
}
