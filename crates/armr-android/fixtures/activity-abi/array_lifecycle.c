/* MIT. Guest JNI primitive array elements/copy release modes. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *Table;
#define OP(t,o,n) ((t)((*(const Table *)(o))[n]))
typedef void *(*New)(void*,int);
typedef void *(*Get)(void*,void*,unsigned char*);
typedef void (*Release)(void*,void*,void*,int);
typedef void (*Region)(void*,void*,int,int,void*);
typedef void *(*WithRef)(void*,void*);
typedef void *(*Find)(void*,const char*);
typedef unsigned char (*Same)(void*,void*,void*);
typedef unsigned char (*Pending)(void*);
typedef void (*Clear)(void*);
static int eq(const uint8_t *a,const uint8_t *b,int n){for(int i=0;i<n;i++)if(a[i]!=b[i])return 0;return 1;}
static int probe(void *env,int new_slot,int width,const char *descriptor){
    void *a=OP(New,env,new_slot)(env,2);void *alias=OP(WithRef,env,25)(env,a);
    if(!a||!alias)return 0;
    void *cls=OP(WithRef,env,31)(env,a);
    if(!cls||!OP(Same,env,24)(env,cls,OP(Find,env,6)(env,descriptor)))return 0;
    const int n=2*width; uint8_t expected[16],out[16],copy=0;
    for(int i=0;i<n;i++)expected[i]=0xf0-i;
    OP(Region,env,new_slot+32)(env,a,0,2,expected);
    uint8_t *buf=OP(Get,env,new_slot+8)(env,a,&copy);
    if(!buf||copy!=1||((uintptr_t)buf % width)!=0||!eq(buf,expected,n))return 0;
    buf[0]=0x11;OP(Release,env,new_slot+16)(env,alias,buf,1); /* COMMIT; still leased */
    OP(Region,env,new_slot+24)(env,alias,0,2,out);expected[0]=0x11;if(!eq(expected,out,n))return 0;
    buf[0]=0x22;
    if(OP(Find,env,6)(env,"missing/Probe")||!OP(Pending,env,228)(env))return 0;
    OP(Release,env,new_slot+16)(env,a,buf,2); /* ABORT; no copy, allowed while pending */
    OP(Clear,env,17)(env);
    OP(Region,env,new_slot+24)(env,a,0,2,out);if(!eq(expected,out,n))return 0;
    buf=OP(Get,env,new_slot+8)(env,alias,0);if(!buf)return 0;buf[n-1]=0x33;
    OP(Release,env,new_slot+16)(env,a,buf,0); /* copy and retire */
    OP(Region,env,new_slot+24)(env,alias,0,2,out);expected[n-1]=0x33;
    if(!eq(expected,out,n))return 0;
    void *empty=OP(New,env,new_slot)(env,0);buf=OP(Get,env,new_slot+8)(env,empty,0);if(!buf)return 0;
    OP(Release,env,new_slot+16)(env,empty,buf,0);
    return 1;
}
static void *save(ANativeActivity *a,size_t *n){*n=0;if(!a->instance)return 0;uint8_t *p=malloc(1);if(!p)return 0;*p=3;*n=1;return p;}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *s,size_t n){
 (void)s;(void)n;
 if(probe(a->env,176,1,"[B")&&probe(a->env,179,4,"[I")&&probe(a->env,180,8,"[J")){a->instance=(void*)(uintptr_t)1;a->callbacks->onSaveInstanceState=save;}
}
