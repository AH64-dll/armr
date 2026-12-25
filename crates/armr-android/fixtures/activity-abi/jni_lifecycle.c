/* MIT. Original JNI + NativeActivity calling-convention oracle, ARM64 little-endian.
 * Use the real AOSP ANativeActivity layout, and call a deliberately small set
 * of JNI C ABI entries by their specified table indices. No Java/Dex classes. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *table;
#define ENTRY(type,obj,n) ((type)((*(const table *)(obj))[n]))
typedef int32_t (*GetEnv)(void *, void **, int32_t);
typedef int32_t (*Version)(void *);
typedef void *(*UnaryRef)(void *, void *);
typedef void *(*Named)(void *, const char *);
typedef unsigned char (*Same)(void *, void *, void *);
typedef int32_t (*Len)(void *, void *);
enum { V16=0x00010006 };
__attribute__((visibility("default"))) int32_t JNI_OnLoad(void *vm, void *reserved) {
    void *env=0; if(reserved || ENTRY(GetEnv,vm,6)(vm,&env,V16)!=0 || !env || ENTRY(Version,env,4)(env)!=V16) return -1;
#ifdef ARMR_NEGATIVE_JNI_VERSION
    return 0x123456;
#else
    return V16;
#endif
}
static void *save(ANativeActivity *a,size_t *n) {
    *n=0;if((uintptr_t)a->instance!=1)return 0;
    uint8_t *b=malloc(4);if(!b)return 0;b[0]='J';b[1]='N';b[2]='I';b[3]='!';*n=4;return b;
}
static void destroy(ANativeActivity *a){a->instance=0;}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *saved,size_t len){
    (void)saved;(void)len;
    void *e=0;void *vm=(void *)a->vm;
    if(!vm||!a->env||!a->clazz||ENTRY(GetEnv,vm,6)(vm,&e,V16)!=0 || e!=a->env)return;
    void *cls=ENTRY(UnaryRef,e,31)(e,a->clazz);
    void *named=ENTRY(Named,e,6)(e,"android/app/NativeActivity");
    void *s=ENTRY(Named,e,167)(e,"N\300\200D");
    if(!cls||!named||!s||!ENTRY(Same,e,24)(e,cls,named)||ENTRY(Len,e,164)(e,s)!=3)return;
    /* Intentionally rely on implicit JNI callback-frame cleanup for three locals. */
    a->instance=(void *)(uintptr_t)1;
    a->callbacks->onSaveInstanceState=save;a->callbacks->onDestroy=destroy;
}
