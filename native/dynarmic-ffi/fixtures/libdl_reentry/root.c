/* Original root uses actual guest libdl PLT calls. */
#include "abi.h"
#ifdef ARMR_STARTUP
extern u64 plugin_status(void);
u64 root_marker(void){return 83;}
static u64 root_started=0;
__attribute__((constructor)) static void root_init(void){
    if(plugin_status()!=1)return;
    void*h=dlopen("root.so",2);if(!h)return;
    value_fn value=(value_fn)dlsym(h,"root_marker");
    if(!value||value()!=83||dlclose(h))return;
    root_started=1;
}
#endif
u64 fixture_reentrant(void){
#ifdef ARMR_STARTUP
    if(root_started!=1)return 9;
#endif
    if(dlopen("unapproved.so",2)||!dlerror()||dlerror())return 1;
    void *one=dlopen("plugin.so",2);if(!one)return 2;
    value_fn status=(value_fn)dlsym(one,"plugin_status"), count=(value_fn)dlsym(one,"plugin_count"),
       saved=(value_fn)dlsym(one,"plugin_saved"), value=(value_fn)dlsym(one,"plugin_value");
    if(!status||!count||!saved||!value||status()!=1||count()!=1||saved()!=(u64)one||value()!=31)return 3;
    if(dlclose(one)||dlclose(one))return 4; // outer and constructor recursive reference
    if(dlsym(one,"plugin_value")||!dlerror()||dlerror())return 5;
    if(dlclose(one)!=-1||!dlerror()||dlerror())return 6;
    void *again=dlopen("plugin.so",1);if(!again||again==one||count()!=1)return 7;
    if(dlopen("/unapproved/libdl.so",2)||!dlerror()||dlerror())return 8;
#ifdef ARMR_NESTED
    void*child=dlopen("nested.so",2);if(!child)return 10;
    value_fn child_count=(value_fn)dlsym(child,"nested_count");
    value_fn child_value=(value_fn)dlsym(child,"nested_value");
    if(!child_count||!child_value||child_count()!=1||child_value()!=40||dlclose(child))return 11;
#endif
    // Retain the reopened handle until process teardown: the host should
    // discard it exactly once, without running the constructor again.
    return 79;
}
