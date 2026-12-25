/* MIT. Original, minimal Android LP64 libdl/JNI fixture declarations. */
#pragma once
#include <stdint.h>
struct armr_phdr {uint32_t type,flags;uint64_t offset,va,pa,filesz,memsz,align;};
struct armr_phdr_info {uint64_t bias;const char*name;const struct armr_phdr*headers;__UINT16_TYPE__ count;uint64_t adds,subs,tls_id,tls_data;};
struct armr_dl_info {const char *name;const void *base,*symbol,*symbol_address;};
typedef int(*armr_visit)(const struct armr_phdr_info*,uint64_t,void*);
extern void*dlopen(const char*,int);
extern void*dlsym(void*,const char*);
extern int dlclose(void*);
extern const char*dlerror(void);
extern int dladdr(const void*,struct armr_dl_info*);
extern int dl_iterate_phdr(armr_visit,void*);
typedef const void *const *armr_table;
#define JNI_ENTRY(type,obj,n) ((type)((*(const armr_table *)(obj))[n]))
typedef int32_t(*armr_get_env)(void*,void**,int32_t);
typedef int32_t(*armr_version)(void*);
typedef void*(*armr_unary)(void*,void*);
typedef void*(*armr_named)(void*,const char*);
typedef uint8_t(*armr_same)(void*,void*,void*);
typedef uint64_t(*armr_value)(void);
#define EXPORT __attribute__((visibility("default")))
#define JNI_V16 0x00010006
_Static_assert(sizeof(struct armr_phdr_info)==64,"LP64 phdr_info");
_Static_assert(sizeof(struct armr_phdr)==56,"AArch64 original ELF PHDR");
static inline int armr_equal(const char*a,const char*b){while(*a && *a==*b){++a;++b;}return *a==*b;}
