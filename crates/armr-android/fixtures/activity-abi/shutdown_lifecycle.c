/* MIT. Intentionally keep two owned guest copies and a global alive to test host teardown. */
#include <android/native_activity.h>
#include <stdint.h>
typedef const void *const *Table;
#define OP(t,o,n) ((t)((*(const Table *)(o))[n]))
typedef void *(*Array)(void*,int);
typedef void *(*Utf)(void*,const char*);
typedef void *(*Get)(void*,void*,void*);
typedef void *(*Ref)(void*,void*);
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *s,size_t n){
 (void)s;(void)n; void *e=a->env;void *str=OP(Utf,e,167)(e,"own");void *arr=OP(Array,e,176)(e,8);
 if(!str||!arr)return;
 /* This guest intentionally fails to release either buffer or the global.
  * The terminating host may discard all three without trusting guest code. */
 const char *bytes=OP(Get,e,169)(e,str,0); char *copy=OP(Get,e,184)(e,arr,0);
 if(!bytes||!copy)return;copy[0]=bytes[0];a->instance=OP(Ref,e,21)(e,arr);
}
