/* MIT. Source-owned guest ARM64 ELF. JNI_OnLoad starts actual pthreads; no
 * Java classfile, ART, IPC, network, external APK or guest filesystem. */
#include <stdint.h>
typedef const void *const *Table;
#define CALL(type,obj,n) ((type)((*(const Table *)(obj))[n]))
enum {V16=0x10006};
typedef int (*GetEnv)(void*,void**,int);
typedef int (*Attach)(void*,void**,const void*);
typedef int (*Detach)(void*);
typedef int (*GetVm)(void*,void**);
typedef void*(*Find)(void*,const char*);
typedef void*(*Ref)(void*,void*);
typedef void(*Delete)(void*,void*);
typedef int(*Length)(void*,void*);
typedef unsigned char(*Check)(void*);
typedef int(*Raise)(void*,void*,const char*);
extern int pthread_create(uintptr_t*,const void*,void*(*)(void*),void*);
extern int pthread_join(uintptr_t,void**);
static void *root_env,*global_string;
static uintptr_t env_a,env_b;
static void* work(void*vm){
    void*e=(void*)1,*e2=0,*same_vm=0; struct {int32_t version;const char*name;void*group;} bad={0x8080,0,0},ok={V16,0,0};
    if(CALL(GetEnv,vm,6)(vm,&e,V16)!=-2||e)return 0;
    if(CALL(Attach,vm,4)(vm,&e,&bad)!=-3||e)return 0;
    if(CALL(Attach,vm,4)(vm,&e,&ok)||!e||e==root_env)return 0;
    env_a=(uintptr_t)e;
    if(CALL(Attach,vm,4)(vm,&e2,0)||e2!=e||CALL(GetVm,e,219)(e,&same_vm)||same_vm!=vm)return 0;
    if(CALL(Length,e,164)(e,global_string)!=4)return 0;
    void*cls=CALL(Find,e,6)(e,"java/lang/IllegalStateException");
    if(!cls||CALL(Raise,e,14)(e,cls,"worker")||!CALL(Check,e,228)(e))return 0;
    if(CALL(Detach,vm,5)(vm)||CALL(GetEnv,vm,6)(vm,&e2,V16)!=-2||e2)return 0;
    if(CALL(Attach,vm,4)(vm,&e2,0)||!e2||e2==e||e2==root_env||CALL(Check,e2,228)(e2))return 0;
    env_b=(uintptr_t)e2;
    if(CALL(Length,e2,164)(e2,global_string)!=4 || CALL(Detach,vm,5)(vm) || CALL(Detach,vm,5)(vm))return 0;
    return (void*)(uintptr_t)0x4a31;
}
static void* leave_attached(void*vm){
    void*e=0;if(CALL(Attach,vm,4)(vm,&e,0)||!e||e==root_env||(uintptr_t)e==env_a||(uintptr_t)e==env_b)return 0;
    if(CALL(Length,e,164)(e,global_string)!=4||CALL(Check,e,228)(e))return 0;
    void*cls=CALL(Find,e,6)(e,"java/lang/IllegalStateException");
    if(!cls||CALL(Raise,e,14)(e,cls,"left attached")||!CALL(Check,e,228)(e))return 0;
    /* Intentionally omit Detach. The harness must report implicit cleanup. */
    return (void*)(uintptr_t)0x4a32;
}
__attribute__((visibility("default"))) int JNI_OnLoad(void*vm,void*reserved){
    if(reserved||!vm||CALL(GetEnv,vm,6)(vm,&root_env,V16)||!root_env)return -1;
    void*local=CALL(Find,root_env,167)(root_env,"root");if(!local)return -1;
    global_string=CALL(Ref,root_env,21)(root_env,local);if(!global_string)return -1;
    CALL(Delete,root_env,23)(root_env,local);
    uintptr_t a=0,b=0;void*out=0;
    if(pthread_create(&a,0,work,vm)||pthread_join(a,&out)||(uintptr_t)out!=0x4a31)return -1;
    if(pthread_create(&b,0,leave_attached,vm)||b==a||pthread_join(b,&out)||(uintptr_t)out!=0x4a32)return -1;
    if(CALL(Check,root_env,228)(root_env)||CALL(Length,root_env,164)(root_env,global_string)!=4)return -1;
    CALL(Delete,root_env,22)(root_env,global_string);global_string=0;return V16;
}
