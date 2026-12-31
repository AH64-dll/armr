#pragma once
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrFrameTimings {
    uint64_t mean_ns, p50_ns, p95_ns, p99_ns, max_ns;
} ArmrFrameTimings;
// ARMR_STARTUP_TIMING=1: once per process, report elapsed host time from
// probe entry. These are successful milestones, not playable/visible frames.
typedef enum ArmrStartupStage {
    ARMR_STARTUP_MODULES_LOADED = 1,
    ARMR_STARTUP_INITIALIZERS_DONE = 2,
    ARMR_STARTUP_FIRST_SURFACE_SWAP = 3,
} ArmrStartupStage;
void armr_startup_begin_v1(void);
void armr_startup_mark_v1(uint32_t stage);
// Remaining monotonic interval after render and present; zero if already late.
uint64_t armr_frame_delay(uint64_t period, uint64_t elapsed);
// Accept up to 120 monotonic host frame intervals (not GPU timings).
int32_t armr_frame_timings(const uint64_t* samples, size_t count, ArmrFrameTimings* out);
#ifdef __cplusplus
}
static_assert(sizeof(ArmrFrameTimings) == 5 * sizeof(uint64_t));
#endif
