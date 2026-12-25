/* MIT. Fresh explicitly catalogued DSO loaded from another DSO constructor.
 * Its own real PLT calls bind the still-owner-visible ancestor. */
#include "abi.h"
extern u64 plugin_value(void);
static u64 ready,count;
u64 nested_value(void){return plugin_value()+9;}
u64 nested_ready(void){return ready;}
u64 nested_count(void){return count;}
static int visit4(const struct row*r,u64 size,void*ctx){
    if(size!=64||!r->name||!r->headers||!r->n||r->adds!=4||r->subs)return 17;
    ++*(u64*)ctx;return 0;
}
__attribute__((constructor)) static void init(void){
    ++count;if(plugin_value()!=31||nested_value()!=40)return;
    void*h=dlopen("plugin.so",2);if(!h)return;
    value_fn p=(value_fn)dlsym(h,"plugin_value");
    if(!p||p()!=31||dlclose(h))return;
    void*self=dlopen("nested.so",2);if(!self)return;
    p=(value_fn)dlsym(self,"nested_value");
    if(!p||p()!=40||dlclose(self))return;
    u64 n=0;if(dl_iterate_phdr(visit4,&n)||n!=4)return;
#ifdef ARMR_NESTED_FAULT
    __asm__ volatile("brk #0");
#endif
    ready=1;
}
