#include "abi.h"
extern __thread u64 external_tls;
extern __thread u64 external_zero;
extern u64 provider_read(void);
static __thread __attribute__((aligned(64))) u64 local_tls=7;
static int startup_ok;
__attribute__((constructor)) static void initialize(void){
    void *h=dlopen("provider.so",2);if(!h)return;
    u64* p=(u64*)dlsym(h,"external_tls");
    if(p==&external_tls && *p==13 && dlclose(h)==0)startup_ok=1;
}
static int eq(const char*a,const char*b){while(*a && *a==*b){++a;++b;}return *a==*b;}
static int visit(const struct row*r,u64 size,void*ctx){
    if(size!=64||r->adds!=3||r->subs)return 9;
    if(eq(r->name,"root.so")){if(!r->tls||r->tls_data!=(u64)&local_tls)return 10;}
    else if(eq(r->name,"provider.so")){if(!r->tls||r->tls_data!=(u64)&external_tls)return 11;}
    else if(eq(r->name,"late.so")){if(r->tls||r->tls_data)return 12;}
    else return 13;
    (*(u64*)ctx)++;return 0;
}
u64 fixture_tls_loader(u64 delta){
    if(!startup_ok)return 1;
    void *h=dlopen("provider.so",2); if(!h)return 2;
    u64 *p=(u64*)dlsym(h,"external_tls");
    if(p!=&external_tls||dlclose(h))return 3;
    void *late=dlopen("late.so",2);if(!late)return 4;
    value_fn late_read=(value_fn)dlsym(late,"late_read");
    u64 state=provider_read();if(!late_read || late_read()!=state || dlclose(late))return 5;
    u64 n=0;if(dl_iterate_phdr(visit,&n)!=0||n!=3)return 6;
    if(dlopen("new-tls.so",2)||!dlerror()||dlerror())return 7;
    u64 out=local_tls*100000+state;local_tls+=delta;*p+=delta;++external_zero;return out;
}
