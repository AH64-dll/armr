#ifndef ARMR_NATIVE_AAUDIO_H
#define ARMR_NATIVE_AAUDIO_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/* The plan contains guest *values*, never host pointers. Data tickets leave
 * arguments[2] empty until the adapter has acquired and cleared guest PCM. */
typedef struct ArmrAAudioGuestPlanV1 {
    uint64_t arguments[4];
    uint32_t pcm_bytes;
    uint32_t kind;
} ArmrAAudioGuestPlanV1;

enum {
    ARMR_AAUDIO_REJECT_DATA = 0,
    ARMR_AAUDIO_CALL_DATA = 1,
    ARMR_AAUDIO_CALL_ERROR = 2,
    ARMR_AAUDIO_IGNORE_ERROR = 3
};
ArmrAAudioGuestPlanV1 armr_aaudio_guest_plan_v1(uint64_t stream,
    uint64_t function, uint64_t user, uint32_t frames, uint32_t bytes);
#ifdef __cplusplus
}
static_assert(sizeof(ArmrAAudioGuestPlanV1) == 40);
#endif
#endif
