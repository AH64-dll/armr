/* MIT. Actual two borrowed string representations; ownership survives alias,
 * and a pending exception still permits exact buffer release. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef const void *const *table;
#define OP(t,o,n) ((t)((*(const table *)(o))[n]))
typedef unsigned short u16;
typedef void *(*New)(void*,const u16*,int32_t);typedef void *(*Alias)(void*,void*);
typedef const void *(*Acquire)(void*,void*,unsigned char*);
typedef void (*Release)(void*,void*,const void*);
typedef void *(*Find)(void*,const char*);typedef unsigned char (*Pending)(void*);
typedef void (*Clear)(void*);
static void *save(ANativeActivity *a,size_t *n){*n=0;if((uintptr_t)a->instance!=1)return 0;uint8_t *p=malloc(1);if(!p)return 0;*p=9;*n=1;return p;}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *saved,size_t count){
 (void)saved;(void)count;void *e=a->env;const u16 input[]={0x41,0,0xd83d,0xde42};const uint8_t utf[]={65,0xc0,0x80,0xed,0xa0,0xbd,0xed,0xb9,0x82,0};
 void *s=OP(New,e,163)(e,input,4),*alias=OP(Alias,e,25)(e,s);unsigned char copy16=0,copy8=0;
 const u16 *u=OP(Acquire,e,165)(e,s,&copy16);const uint8_t *m=OP(Acquire,e,169)(e,s,&copy8);
 if(!s||!alias||!u||!m||copy16!=1||copy8!=1)return;
 int ok=u[4]==0;for(int i=0;i<4;i++)ok&=(u[i]==input[i]);for(int i=0;i<10;i++)ok&=(m[i]==utf[i]);
 if(OP(Find,e,6)(e,"bogus/missing")!=0||!OP(Pending,e,228)(e))return;
 OP(Release,e,166)(e,alias,u);OP(Release,e,170)(e,s,m);OP(Clear,e,17)(e);
 if(ok){a->instance=(void*)(uintptr_t)1;a->callbacks->onSaveInstanceState=save;}
}
