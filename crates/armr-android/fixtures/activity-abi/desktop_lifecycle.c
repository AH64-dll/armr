/* Original fixed Java Probe workload. Every actual Java operation below must
   reach the opt-in private worker; the guest observes identity + mutable state. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *table;
#define OP(type,obj,n) ((type)((*(const table *)(obj))[n]))
typedef void *(*Find)(void *,const char *);
typedef void *(*FindMethod)(void *,void *,const char *,const char *);
typedef void *(*CallRef)(void *,void *,void *,const void *);
typedef void (*CallVoid)(void *,void *,void *,const void *);
typedef unsigned char (*Same)(void *,void *,void *);
typedef unsigned char (*HasException)(void *);
typedef void (*Clear)(void *);
static void *save(ANativeActivity *a,size_t *n){
    *n=0;if((uintptr_t)a->instance!=1)return 0;
    uint8_t *b=malloc(2);if(!b)return 0;b[0]='J';b[1]='P';*n=2;return b;
}
static void end(ANativeActivity *a){a->instance=0;}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *saved,size_t len){
    (void)saved;(void)len;
    void *e=(void*)a->env;void *cls=OP(Find,e,6)(e,"isomr/Probe");if(!cls)return;
    FindMethod sm=OP(FindMethod,e,113), im=OP(FindMethod,e,33);
    void *probe=sm(e,cls,"probe","()Lisomr/Probe;"),*self=im(e,cls,"instanceProbe","()Lisomr/Probe;"),
         *change=im(e,cls,"voidProbe","()V"),*state=im(e,cls,"voidProbeResult","()Lisomr/Probe;"),
         *stat=sm(e,cls,"staticVoidProbe","()V");
    if(!probe||!self||!change||!state||!stat)return;
    if(im(e,cls,"notDefined","()V")||!OP(HasException,e,228)(e))return;
    OP(Clear,e,17)(e);
    void *p=OP(CallRef,e,116)(e,cls,probe,0);if(!p)return;
    CallRef call=OP(CallRef,e,36);Same same=OP(Same,e,24);
    if(!same(e,p,call(e,p,self,0))||call(e,p,state,0))return;
    OP(CallVoid,e,63)(e,p,change,0);if(!same(e,p,call(e,p,state,0)))return;
    OP(CallVoid,e,143)(e,cls,stat,0);a->instance=(void*)(uintptr_t)1;
    a->callbacks->onSaveInstanceState=save;a->callbacks->onDestroy=end;
}
