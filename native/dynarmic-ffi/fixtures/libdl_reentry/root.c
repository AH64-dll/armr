/* Original root uses actual guest libdl PLT calls. */
#include "abi.h"
u64 fixture_reentrant(void){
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
    // Retain the reopened handle until process teardown: the host should
    // discard it exactly once, without running the constructor again.
    return 79;
}
