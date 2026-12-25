/* MIT. A real dynamically linked, TLS-free module. Its callback is installed
 * into the activity's guest callback table after dlopen and dlsym. */
#include <android/native_activity.h>
#include "loader.h"
#include <stdlib.h>
extern _Thread_local volatile uint64_t armr_loader_tls;
extern int armr_loader_mark(int,int);
static uint8_t *token;
static uint64_t ready;
EXPORT uint64_t armr_late_value(void){return armr_loader_tls;}
static int visit(const struct armr_phdr_info *p,uint64_t size,void *data){
    if(size!=64||!p||!p->name||!p->headers||!p->count||p->adds!=3||p->subs)return 90;
    for(unsigned i=0;i<p->count;i++){
        if(p->headers[i].type!=1)continue;
        if(p->headers[i].flags&1){
            if(armr_equal(p->name,"libarmrload-provider.so")){
                if(!p->tls_id||p->tls_data!=(uint64_t)&armr_loader_tls)return 91;
            }else if(armr_equal(p->name,"libarmrfixture.so")){
                if(!p->tls_id||!p->tls_data)return 92;
            }else if(armr_equal(p->name,"libarmrload-late.so")){
                if(p->tls_id||p->tls_data)return 93;
            }else return 94;
            ++*(uint64_t*)data;return 0;
        }
    }
    return 95;
}
__attribute__((constructor)) static void initialize(void){
    volatile uint64_t guard=0xa113e64L;
    if(armr_loader_tls!=46)return;
    token=malloc(1);if(!token)return;
    ++armr_loader_tls;
    /* Exact same-owner constructor reentry must not invoke initialize twice. */
    void*h=dlopen("libarmrload-late.so",2);if(!h)return;
    armr_value value=(armr_value)dlsym(h,"armr_late_value");
    if(!value||value()!=47||dlclose(h))return;
    struct armr_dl_info info={0};
    if(!dladdr((void*)value,&info)||!armr_equal(info.name,"libarmrload-late.so")||!info.base)return;
    uint64_t seen=0;
    if(dl_iterate_phdr(visit,&seen)||seen!=3||guard!=0xa113e64L)return;
    if(armr_loader_mark(4,5))ready=1;
}
EXPORT uint64_t armr_late_ready(void){return ready;}
EXPORT void* armr_late_save(ANativeActivity*a,size_t*n){
    *n=0;
    if(!a||!a->env||!a->clazz||!ready||armr_loader_tls!=47)return 0;
    void*e=(void*)a->env;
    if(JNI_ENTRY(armr_version,e,4)(e)!=JNI_V16)return 0;
    void *actual=JNI_ENTRY(armr_unary,e,31)(e,a->clazz);
    void *named=JNI_ENTRY(armr_named,e,6)(e,"android/app/NativeActivity");
    if(!actual||!named||!JNI_ENTRY(armr_same,e,24)(e,actual,named))return 0;
    uint8_t*p=malloc(6);if(!p)return 0;
    p[0]='L';p[1]='D';p[2]='R';p[3]=47;p[4]=8;p[5]=(uint8_t)(uintptr_t)a->instance;
    *n=6;return p;
}
__attribute__((destructor)) static void finish(void){
    if(ready&&armr_loader_tls==47&&armr_loader_mark(7,8)){free(token);token=0;ready=0;}
}
