extern __thread unsigned long external_tls;
extern __thread unsigned long external_zero;
extern unsigned long provider_read(void);
static __thread __attribute__((aligned(64))) unsigned long local_tls=7;
unsigned long fixture_tls(unsigned long delta){
    unsigned long state=provider_read();
    if(state!=external_tls*100+external_zero)return 0;
    unsigned long out=local_tls*100000+state;
    local_tls+=delta;external_tls+=delta;++external_zero;
    return out;
}
