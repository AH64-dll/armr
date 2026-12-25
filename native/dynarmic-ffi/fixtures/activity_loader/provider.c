/* MIT. An explicitly admitted startup dependency owns real static TLS and one
 * guest allocation. Its destructor verifies the entire process finalizer order. */
#include "loader.h"
#include <stdlib.h>
EXPORT _Thread_local volatile uint64_t armr_loader_tls=40;
static int phase;
static uint8_t *token;
__attribute__((constructor)) static void initialize(void){
    if(armr_loader_tls==40){token=malloc(1);if(token){++armr_loader_tls;phase=1;}}
}
EXPORT int armr_loader_mark(int from,int to){
    if(phase!=from)return 0;
    phase=to;return 1;
}
__attribute__((destructor)) static void finish(void){
    if(phase==9&&armr_loader_tls==47&&token){free(token);token=0;phase=10;}
}
