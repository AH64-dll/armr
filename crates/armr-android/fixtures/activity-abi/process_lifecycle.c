/* MIT. Original ELF initializer/terminator + JNI-on-load activity example. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
#ifdef ARMR_HELPER
extern int armr_process_mark(int,int);
#else
static int armr_process_mark(int old,int next){(void)old;(void)next;return 1;}
#endif
#ifdef ARMR_STATIC_TLS
__attribute__((visibility("default"))) extern _Thread_local volatile int armr_helper_tls;
static _Thread_local volatile int private_start=13;
static _Thread_local volatile int private_zero;
static int tls_start(void){
 if(private_start!=13||private_zero!=0||armr_helper_tls!=18)return 0;
 armr_helper_tls+=3;private_zero=22;return 1;
}
static int tls_check(void){return private_start==13&&private_zero==22&&armr_helper_tls==21;}
#else
static int tls_start(void){return 1;}static int tls_check(void){return 1;}
#endif
#ifdef ARMR_PACKAGE_ASSETS
extern void armr_package_assets(ANativeActivity*,void*,size_t);
static void *(*read_asset_result)(ANativeActivity*,size_t*);
#endif
static int step;
static uint8_t *owned;
static void first(int argc,char **argv,char **envp){
    static const char want[]="armr-owned-fixture";
    if(argc!=1||!argv||!argv[0]||argv[1]||!envp||envp[0])return;
    for(size_t i=0;i<sizeof want;i++)if(argv[0][i]!=want[i])return;
    if(!tls_start()||!armr_process_mark(1,2))return;owned=malloc(1);if(owned)step=1;
}
static void second(int argc,char **argv,char **envp){(void)argc;(void)argv;(void)envp;if(step==1)step=2;}
static void last(void){if(step==7 && tls_check() && armr_process_mark(2,3)){free(owned);owned=0;step=8;}}
static void before_last(void){if(step==6)step=7;}
typedef void (*Ctor)(int,char**,char**);
typedef void (*Dtor)(void);
__attribute__((section(".init_array.00101"),used)) static const Ctor early=first;
__attribute__((section(".init_array.00102"),used)) static const Ctor late=second;
__attribute__((section(".fini_array.00101"),used)) static const Dtor ends=last;
__attribute__((section(".fini_array.00102"),used)) static const Dtor prior=before_last;
__attribute__((visibility("default"))) int JNI_OnLoad(void *vm,void *reserved){
    if(!tls_check()||step!=2||!vm||reserved)return 0;step=3;return 0x10006;
}
__attribute__((visibility("default"))) void JNI_OnUnload(void *vm,void *reserved){
    if(tls_check() && vm && !reserved && step==5)step=6;
}
static void destroy(ANativeActivity *a){(void)a;if(step==4)step=5;}
static void *save(ANativeActivity *a,size_t *n){
    (void)a;*n=0;if(!tls_check()||step!=4)return 0;
#ifdef ARMR_PACKAGE_ASSETS
    size_t len=0;uint8_t *assets=read_asset_result(a,&len);if(!assets||len!=3){if(assets)free(assets);return 0;}
    uint8_t *p=malloc(4);if(!p){free(assets);return 0;}p[0]=4;for(size_t i=0;i<3;i++)p[1+i]=assets[i];free(assets);*n=4;return p;
#else
    uint8_t *p=malloc(1);if(!p)return 0;*p=4;*n=1;return p;
#endif
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *s,size_t n){
    (void)s;(void)n;if(!tls_check()||step!=3)return;
#ifdef ARMR_PACKAGE_ASSETS
    armr_package_assets(a,s,n);if(!a->callbacks->onSaveInstanceState)return;
    read_asset_result=a->callbacks->onSaveInstanceState;
#endif
    step=4;a->callbacks->onSaveInstanceState=save;a->callbacks->onDestroy=destroy;
}
