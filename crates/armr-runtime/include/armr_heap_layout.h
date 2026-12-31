#pragma once
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
/* Bounded named "legacy"/"compact" or explicit numeric guest address.
 * Returns zero for invalid, overlapping or unaligned placement. */
uint64_t armr_profile_heap_base_v1(const uint8_t* option, size_t n, uint64_t legacy,
                                   size_t bytes, uint64_t first_image, uint64_t imports);
#ifdef __cplusplus
}
#endif
