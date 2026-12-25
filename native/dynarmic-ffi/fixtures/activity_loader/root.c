/* MIT. Original NativeActivity process control. Actual startup JNI + static
 * TLS + pending dlsym, then late module callback and reverse finalization. */
#include <android/native_activity.h>
#include "loader.h"
#include <stdlib.h>
extern _Thread_local volatile uint64_t armr_loader_tls;
extern int armr_loader_mark(int,int);
static _Thread_local __attribute__((aligned(64))) volatile uint64_t root_local=7;
static void *late_handle;
static uint8_t *token;
static int stage;
EXPORT uint64_t armr_root_value(void){return root_local;}
__attribute__((constructor)) static void initialize(void){
    if(root_local!=7||armr_loader_tls!=41)return;
    void*p=dlopen("libarmrload-provider.so",2);if(!p)return;
    volatile uint64_t*t=(volatile uint64_t*)dlsym(p,"armr_loader_tls");
    if(t!=&armr_loader_tls||*t!=41||dlclose(p))return;
    root_local=8;*t+=2;
    void*h=dlopen("libarmrfixture.so",2);if(!h)return;
    armr_value value=(armr_value)dlsym(h,"armr_root_value");
    if(!value||value()!=8||dlclose(h))return;
    token=malloc(1);if(token&&armr_loader_mark(1,2))stage=1;
}
EXPORT int JNI_OnLoad(void*vm,void*reserved){
    void*env=0;
    if(stage!=1||root_local!=8||armr_loader_tls!=43||!vm||reserved)return -1;
    if(JNI_ENTRY(armr_get_env,vm,6)(vm,&env,JNI_V16)!=0||!env||JNI_ENTRY(armr_version,env,4)(env)!=JNI_V16)return -1;
    if(!armr_loader_mark(2,3))return -1;
    stage=2;return JNI_V16;
}
static void destroy(ANativeActivity*a){
    (void)a;
    if(stage==3&&late_handle&&dlclose(late_handle)==0&&armr_loader_mark(5,6)){late_handle=0;stage=4;}
}
EXPORT void ANativeActivity_onCreate(ANativeActivity*a,void*saved,size_t n){
    if(!a||stage!=2||root_local!=8||armr_loader_tls!=43)return;
    uintptr_t restored=1;
    if(n){
        const uint8_t*b=saved;
        if(!b||n!=6||b[0]!='L'||b[1]!='D'||b[2]!='R'||b[3]!=47||b[4]!=8||b[5]!=1)return;
        restored=2;
    }
    if(!armr_loader_mark(3,4))return;
    armr_loader_tls+=3;
    late_handle=dlopen("libarmrload-late.so",2);if(!late_handle)return;
    armr_value ready=(armr_value)dlsym(late_handle,"armr_late_ready");
    void*(*save)(ANativeActivity*,size_t*)=(void*(*)(ANativeActivity*,size_t*))dlsym(late_handle,"armr_late_save");
    if(!ready||ready()!=1||!save||armr_loader_tls!=47)return;
    /* newtls is included in the authorized catalog, but adding TLS to the
       frozen startup template is unsupported. A missing name is separate. */
    if(dlopen("libarmrload-newtls.so",2)||!dlerror()||dlerror())return;
    if(dlopen("not-authorized.so",2)||!dlerror()||dlerror())return;
    a->instance=(void*)restored;a->callbacks->onSaveInstanceState=save;
    a->callbacks->onDestroy=destroy;stage=3;
}
EXPORT void JNI_OnUnload(void*vm,void*reserved){
    if(vm&&!reserved&&stage==4&&root_local==8&&armr_loader_tls==47&&armr_loader_mark(6,7))stage=5;
}
__attribute__((destructor)) static void finish(void){
    if(stage==5&&armr_loader_mark(8,9)){free(token);token=0;stage=6;}
}
