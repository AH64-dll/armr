/* MIT. Refusal control: late TLS-bearing DSO is explicitly included in the
 * authorized catalog, but cannot enlarge the established per-thread layout. */
#include "loader.h"
EXPORT _Thread_local uint64_t later_tls=99;
EXPORT uint64_t armr_later_value(void){return later_tls;}
