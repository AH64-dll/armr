/* MIT. Real JNIEnv/GetJavaVM and typed throwable identity across two raises.
 * This test does not construct arbitrary Java classes or invoke their code. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *Table;
#define CALL(type,obj,n) ((type)((*(const Table *)(obj))[n]))
typedef int32_t (*GetVm)(void*,void**);
typedef int32_t (*GetEnv)(void*,void**,int32_t);
typedef void* (*Find)(void*,const char*);
typedef int32_t (*Raise)(void*,void*);
typedef int32_t (*New)(void*,void*,const char*);
typedef unsigned char (*Check)(void*);
typedef void (*Clear)(void*);
typedef void* (*Occurred)(void*);
typedef unsigned char (*Type)(void*,void*,void*);
enum {V16=0x10006};
static void *save(ANativeActivity*a,size_t*n){
    (void)a;*n=0;uint8_t*p=malloc(2);if(p){p[0]='T';p[1]='H';*n=2;}return p;
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity*a,void*p,size_t n){
    (void)p;(void)n;void*e=(void*)a->env,*v=0,*e2=0;
    if(CALL(GetVm,e,219)(e,&v)||v!=(void*)a->vm||CALL(GetEnv,v,6)(v,&e2,V16)||e2!=e)return;
    void*c=CALL(Find,e,6)(e,"java/lang/IllegalStateException"),*super=CALL(Find,e,6)(e,"java/lang/Throwable"),*other=CALL(Find,e,6)(e,"java/lang/Error");
    if(!c||!super||!other||CALL(New,e,14)(e,c,"A\300\200B")||!CALL(Check,e,228)(e))return;
    void*first=CALL(Occurred,e,15)(e);CALL(Clear,e,17)(e);
    if(!first || !CALL(Type,e,32)(e,first,c) || !CALL(Type,e,32)(e,first,super) ||CALL(Type,e,32)(e,first,other)||!CALL(Type,e,32)(e,0,other))return;
    if(CALL(Raise,e,13)(e,first)||!CALL(Check,e,228)(e))return;
    void*again=CALL(Occurred,e,15)(e);CALL(Clear,e,17)(e);
    if(!again||!CALL(Type,e,24)(e,first,again)||CALL(Check,e,228)(e))return;
    a->callbacks->onSaveInstanceState=save;
}
