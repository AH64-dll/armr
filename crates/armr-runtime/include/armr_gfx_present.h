/* CPU presentation helpers for packed, 4-byte host GL readbacks.
 * Additive static C ABI; the caller owns buffers. No guest pointers.
 * Both functions return 1 on success. Invalid lengths (including zero,
 * non-pixel multiples or over 64 MiB) and null pointers return 0. */
#ifndef ARMR_GFX_PRESENT_H
#define ARMR_GFX_PRESENT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ArmrPresentStatsV1 {
    uint32_t lit, near_white, nonzero_alpha, max_rgb;
} ArmrPresentStatsV1;

int32_t armr_present_stats_v1(const uint8_t* bytes, size_t len,
                             ArmrPresentStatsV1* out);
int32_t armr_present_swap_rb_v1(uint8_t* bytes, size_t len);

#ifdef __cplusplus
}
#endif
#endif
