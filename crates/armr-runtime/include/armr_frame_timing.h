#pragma once
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrFrameTimings {
    uint64_t mean_ns, p50_ns, p95_ns, p99_ns, max_ns;
} ArmrFrameTimings;
// Accept up to 120 monotonic host frame intervals (not GPU timings).
int32_t armr_frame_timings(const uint64_t* samples, size_t count, ArmrFrameTimings* out);
#ifdef __cplusplus
}
static_assert(sizeof(ArmrFrameTimings) == 5 * sizeof(uint64_t));
#endif
