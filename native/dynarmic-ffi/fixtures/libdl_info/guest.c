/* Project-authored ELF/Android LP64 differential. No Android SDK or libc.
 * Tests the guest observation, including a real reentrant call from callback,
 * rather than checking the host's internal ledger. */
typedef __UINT64_TYPE__ u64;
typedef __UINT16_TYPE__ u16;
struct phdr {unsigned type, flags; u64 off, va, pa, filesz,memsz,align;};
struct row { u64 bias; const char *name; const struct phdr *phdrs;u16 n;u64 adds,subs,tls_id,tls_data;};
struct info {const char *name;void *base,*sym,*symbol_address;};
struct state {unsigned n;int stop;};
typedef int (*callback)(const struct row*,u64,void*);
extern int dl_iterate_phdr(callback,void*);
extern int dladdr(const void*, struct info*);
extern int dependency_value(void);
_Static_assert(sizeof(struct row)==64,"android lp64 phdr_info");
_Static_assert(sizeof(struct phdr)==56,"elf64 phdr");
static int eq(const char *a,const char *b){while(*a && *a==*b){++a;++b;}return *a==*b;}
static int visit(const struct row *p,u64 size,void *data){
    struct state *s=data;if(!s||size!=64||s->n>=2||!p||!p->name||!p->phdrs||p->adds!=2||p->subs||p->tls_id||p->tls_data||!p->n||p->n>48)return 90;
    if(!eq(p->name,s->n?"dep.so":"root.so"))return 91;
    int found_x=0;for(unsigned i=0;i<p->n;i++)if(p->phdrs[i].type==1 && p->phdrs[i].flags&1)found_x=1;
    if(!found_x)return 92;
    struct info result={0};
    if(!dladdr((const void*)p->bias,&result)||result.name!=p->name||result.base!=(void*)p->bias||result.sym||result.symbol_address)return 93;
    ++s->n;
    return s->stop?-3:0;
}
__attribute__((visibility("default"))) u64 fixture_phdr(void){
    struct state s={0,1}; if(dependency_value()!=11)return 1;
    if(dl_iterate_phdr(visit,&s)!=-3||s.n!=1)return 2;
    s.n=0;s.stop=0;if(dl_iterate_phdr(visit,&s)!=0||s.n!=2)return 3;
    struct info info={(void*)1,(void*)1,(void*)1,(void*)1};
    if(dladdr((void*)1,&info)||info.name||info.base||info.sym||info.symbol_address)return 4;
    return 73;
}
