#pragma once
typedef __UINT64_TYPE__ u64;
typedef __UINT16_TYPE__ u16;
struct row{u64 bias;const char*name;const void*headers;u16 n;u64 adds,subs,tls,tls_data;};
typedef int(*visitor)(const struct row*,u64,void*);
extern void*dlopen(const char*,int);
extern void*dlsym(void*,const char*);
extern int dlclose(void*);
extern const char*dlerror(void);
extern int dl_iterate_phdr(visitor,void*);
typedef u64(*value_fn)(void);
