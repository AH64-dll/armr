/* Original initialized and BSS TLS owned by a genuine dependency. */
__thread unsigned long external_tls=13;
__thread unsigned long external_zero;
static const unsigned long sentinel=9;
__thread const unsigned long *external_ptr=&sentinel;
unsigned long provider_read(void){if(*external_ptr!=9)return 0;return external_tls*100+external_zero;}
