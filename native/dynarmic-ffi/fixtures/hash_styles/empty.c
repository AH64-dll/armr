/* A valid DSO with no exported names but a real initializer. GNU hash has no
 * occupied buckets; local hidden ELF code and data aren't dynamic exports. */
static volatile unsigned long sink;
__attribute__((constructor)) static void initialize(void) { sink = 17; }
