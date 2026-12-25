/* Original synthetic JNI registration fixture; no executable guest addresses escape to host JNI. */
#include <android/native_activity.h>
#include <stdint.h>
typedef const void *const *table;
#define OP(type,obj,n) ((type)((*(const table *)(obj))[n]))
typedef struct {const char *name,*signature;void *fnPtr;} Native;
typedef void *(*Clazz)(void *,void *);
typedef int32_t (*Register)(void *,void *,const Native *,int32_t);
typedef int32_t (*Unregister)(void *,void *);
typedef unsigned char (*Same)(void *,void *,void *);
static void *owner;
static int32_t add(void *env,void *self,int32_t a,int32_t b){
 if(!OP(Same,env,24)(env,self,owner))return -9999;
 return a*4+b;
}
static void paused(ANativeActivity *a){void *e=a->env;void *class=OP(Clazz,e,31)(e,a->clazz);(void)OP(Unregister,e,216)(e,class);}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *s,size_t n){
 (void)s;(void)n;void *e=a->env;owner=a->clazz;
 void *cls=OP(Clazz,e,31)(e,a->clazz);Native item={"composite","(II)I",(void*)add};
 if(cls && OP(Register,e,215)(e,cls,&item,1)==0)a->callbacks->onPause=paused;
}
