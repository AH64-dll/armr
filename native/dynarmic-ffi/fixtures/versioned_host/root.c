/* MIT. Original ABI test uses versioned libc PLT imports and later dlopen. */
typedef __SIZE_TYPE__ usize;
typedef __UINT64_TYPE__ u64;
extern void *malloc(usize);
extern void free(void*);
extern void *memcpy(void*,const void*,usize);
extern void *memset(void*,int,usize);
extern usize strlen(const char*);
extern void *dlopen(const char*,int);
extern void *dlsym(void*,const char*);
extern int dlclose(void*);
typedef u64(*value_fn)(void);
u64 fixture_version_host(void){
    unsigned char*p=malloc(32);if(!p)return 1;
    if(memset(p,0x7b,32)!=p||memcpy(p,"version",8)!=p)return 2;
    if(strlen((const char*)p)!=7||p[8]!=0x7b||p[31]!=0x7b)return 3;
    free(p);
    void*h=dlopen("late.so",2);if(!h)return 4;
    value_fn run=(value_fn)dlsym(h,"late_version_value");
    if(!run||run()!=41||dlclose(h))return 5;
    return 81;
}
