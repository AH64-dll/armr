/* MIT. Source-owned JNI object-array lifecycle, optional genuine pthread. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *Table;
#define FN(type,obj,n) ((type)((*(const Table *)(obj))[n]))
typedef void*(*Find)(void*,const char*);
typedef void*(*Ref)(void*,void*);
typedef void*(*Str)(void*,const char*);
typedef void*(*New)(void*,int,void*,void*);
typedef void*(*Get)(void*,void*,int);
typedef void(*Set)(void*,void*,int,void*);
typedef int(*Length)(void*,void*);
typedef unsigned char(*Both)(void*,void*,void*);
typedef void(*Del)(void*,void*);
typedef void*(*Pending)(void*);
typedef void(*Clear)(void*);
#ifdef ARMR_OBJECT_ARRAY_WORKER
extern int pthread_create(uintptr_t*,const void*,void*(*)(void*),void*);
extern int pthread_join(uintptr_t,void**);
typedef int(*Env)(void*,void**,int);
typedef int(*Attach)(void*,void**,const void*);
typedef int(*Detach)(void*);
static void* global;
static uint8_t *token;
static void* worker(void*d){
    ANativeActivity*a=d;void*e=0;if(FN(Env,a->vm,6)(a->vm,&e,0x10006)!=-2||e||FN(Attach,a->vm,4)(a->vm,&e,0)||!e)return 0;
    void*first=FN(Get,e,173)(e,global,0),*second=FN(Get,e,173)(e,global,1);
    if(!first||!second||!FN(Both,e,24)(e,first,second))return 0;
    void*v=FN(Str,e,167)(e,"worker!");if(!v)return 0;
    FN(Set,e,174)(e,global,1,v);
    if(FN(Detach,a->vm,5)(a->vm))return 0;
    return (void*)(uintptr_t)0x31;
}
#endif
static uint8_t reached;
static int error(void*e,const char*name){
    void*x=FN(Pending,e,15)(e);FN(Clear,e,17)(e);
    void*c=FN(Find,e,6)(e,name);int ok=x&&c&&FN(Both,e,32)(e,x,c);
    FN(Del,e,23)(e,x);FN(Del,e,23)(e,c);return ok;
}
static void* save(ANativeActivity*a,size_t*n){
    (void)a;*n=0;if(!reached)return 0;
    uint8_t*b=malloc(3);if(!b)return 0;b[0]='O';b[1]='A';b[2]=reached;*n=3;return b;
}
#ifdef ARMR_OBJECT_ARRAY_WORKER
static void start(ANativeActivity*a){
    uintptr_t t;void*out=0;
    if(reached!=5||pthread_create(&t,0,worker,a)||pthread_join(t,&out)||out!=(void*)(uintptr_t)0x31)return;
    void*e=(void*)a->env;
    void*x=FN(Get,e,173)(e,global,1);
    if(!x||FN(Length,e,164)(e,x)!=7||FN(Both,e,24)(e,x,FN(Get,e,173)(e,global,0)))return;
    reached=7;
}
static void destroy(ANativeActivity*a){
    FN(Del,a->env,22)(a->env,global);global=0;if(token)free(token);token=0;
}
#endif
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity*a,void*s,size_t n){
    void*e=(void*)a->env;
    void*str=FN(Find,e,6)(e,"java/lang/String"),*obj=FN(Find,e,6)(e,"java/lang/Object");
    void*v=FN(Str,e,167)(e,"owned");void*x=FN(New,e,172)(e,2,str,v);
    if(!x||FN(Length,e,171)(e,x)!=2)return;
    FN(Del,e,23)(e,v);
    void*first=FN(Get,e,173)(e,x,0),*second=FN(Get,e,173)(e,x,1);
    if(!first||!second||!FN(Both,e,24)(e,first,second)||FN(Length,e,164)(e,first)!=5)return;
    void*clazz=FN(Ref,e,31)(e,x);
    void*arrcls=FN(Find,e,6)(e,"[Ljava/lang/Object;");
    if(!arrcls||!clazz||!FN(Both,e,32)(e,x,arrcls))return;
    if(n==1&&s&&*(uint8_t*)s==0xfa){
        void*cycle=FN(New,e,172)(e,1,obj,0);FN(Set,e,174)(e,cycle,0,cycle);return;
    }
    if(FN(New,e,172)(e,-1,str,0)||!error(e,"java/lang/NegativeArraySizeException"))return;
    if(FN(New,e,172)(e,70000,str,0)||!error(e,"java/lang/OutOfMemoryError"))return;
    if(FN(Get,e,173)(e,x,-1)||!error(e,"java/lang/ArrayIndexOutOfBoundsException"))return;
    FN(Set,e,174)(e,x,1,obj);if(!error(e,"java/lang/ArrayStoreException"))return;
    if(!FN(Both,e,24)(e,first,FN(Get,e,173)(e,x,1)))return;
    FN(Set,e,174)(e,x,1,0);if(FN(Get,e,173)(e,x,1))return;
    FN(Set,e,174)(e,x,1,first);
    reached=5;a->callbacks->onSaveInstanceState=save;
#ifdef ARMR_OBJECT_ARRAY_WORKER
    global=FN(Ref,e,21)(e,x);token=malloc(1);
    if(!global||!token)return;
    a->callbacks->onStart=start;a->callbacks->onDestroy=destroy;
#endif
}
