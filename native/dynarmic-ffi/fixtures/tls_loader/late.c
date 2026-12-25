extern __thread unsigned long external_tls;
extern __thread unsigned long external_zero;
/* No local PT_TLS: initial-exec references only to a startup dependency. */
unsigned long late_read(void){return external_tls*100+external_zero;}
