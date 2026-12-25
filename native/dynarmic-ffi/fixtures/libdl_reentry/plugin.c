/* Original standalone synthetic plugin. All addresses are guest addresses. */
#include "abi.h"
extern u64 dependency_value(void);
static u64 count,ok;
static void *self_handle;
static int visit(const struct row*r,u64 size,void*data){
    if(size!=64||!r->name||!r->headers||!r->n||r->adds!=3||r->tls||r->tls_data)return 8;
    (*(u64*)data)++;return 0;
}
u64 plugin_value(void){return dependency_value()+20;}
u64 plugin_count(void){return count;}
u64 plugin_status(void){return ok;}
u64 plugin_saved(void){return (u64)self_handle;}
__attribute__((constructor)) static void init(void){
    ++count;self_handle=dlopen("plugin.so",2);if(!self_handle)return;
    void *dep=dlopen("dep.so",2);if(!dep)return;
    value_fn a=(value_fn)dlsym(self_handle,"plugin_value");
    value_fn b=(value_fn)dlsym(dep,"dependency_value");
    if(!a||!b||a()!=31||b()!=11||dlclose(dep))return;
    void *global=dlopen((void*)0,2);if(!global)return;
    if(dlsym(global,"plugin_value")!=(void*)a||dlclose(global))return;
    if(dlsym(self_handle,"owned_nonexistent"))return;
    if(!dlerror()||dlerror())return;
    u64 visited=0;if(dl_iterate_phdr(visit,&visited)||visited!=3)return;
#ifdef ARMR_NESTED
    void *child=dlopen("nested.so",2);if(!child)return;
    value_fn child_ready=(value_fn)dlsym(child,"nested_ready");
    value_fn child_value=(value_fn)dlsym(child,"nested_value");
    if(!child_ready||!child_value||child_ready()!=1||child_value()!=40||dlclose(child))return;
#endif
    ok=1;
}
