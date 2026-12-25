/* MIT. Actual late DSO has versioned libc relocations and needs native host
 * allocation service before its symbol becomes visible. */
typedef __SIZE_TYPE__ usize;
typedef __UINT64_TYPE__ u64;
extern void *malloc(usize);
extern void free(void*);
extern void *memcpy(void*,const void*,usize);
extern void *memset(void*,int,usize);
extern usize strlen(const char*);
static char* token;
static int ready;
__attribute__((constructor)) static void init(void){
    token=malloc(16);if(!token)return;
    if(memset(token,0,16)==token&&memcpy(token,"owned",6)==token&&strlen(token)==5)ready=1;
}
u64 late_version_value(void){
    if(!ready||strlen(token)!=5)return 0;
    return 41;
}
__attribute__((destructor)) static void finish(void){if(ready){free(token);token=0;ready=0;}}
