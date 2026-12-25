/* MIT. Companion DSO for checking dependency-first init and reverse fini. */
#include <stdint.h>
#include <stdlib.h>
#ifdef ARMR_STATIC_TLS
__attribute__((visibility("default"))) _Thread_local volatile int armr_helper_tls=17;
static int tls_start(void){return ++armr_helper_tls==18;}
static int tls_close(void){return armr_helper_tls==21;}
#else
static int tls_start(void){return 1;}
static int tls_close(void){return 1;}
#endif
static int phase;
static uint8_t *token;
__attribute__((constructor)) static void initialize(void){token=malloc(1);if(token && tls_start())phase=1;}
__attribute__((destructor)) static void finish(void){if(phase==3 && tls_close()){free(token);token=0;phase=4;}}
__attribute__((visibility("default"))) int armr_process_mark(int old,int next){
    if(phase!=old)return 0;phase=next;return 1;
}
