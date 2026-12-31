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

typedef struct ArmrPresentPacer ArmrPresentPacer;
ArmrPresentPacer* armr_present_pacer_new_v1(void);
void armr_present_pacer_drop_v1(ArmrPresentPacer*);
uint64_t armr_present_pacer_delay_ns_v1(const ArmrPresentPacer*, double fps);

int32_t armr_present_stats_v1(const uint8_t* bytes, size_t len,
                             ArmrPresentStatsV1* out);
/* Validated LP64 Android buffer descriptor: exactly 48 host output bytes. */
size_t armr_cpu_window_layout_v1(int32_t w,int32_t h,int32_t format,uint64_t guest_bits,uint8_t out[48]);
int32_t armr_present_swap_rb_v1(uint8_t* bytes, size_t len);

#ifdef __cplusplus
}
#endif
#endif
