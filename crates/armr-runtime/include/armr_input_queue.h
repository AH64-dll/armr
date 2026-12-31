#ifndef ARMR_INPUT_QUEUE_H
#define ARMR_INPUT_QUEUE_H
#include "armr_runtime.h"
#ifdef __cplusplus
extern "C" {
#endif
/* Activity creator feeds one queue per runtime; a registered live guest
 * worker may consume it through its own noncallback looper.
 * No host pointers, hardware IDs, arbitrary file descriptors, IME or callback
 * registration. Motion actions use Android 0/1/2/3, key actions 0/1 and
 * mapped Android keycodes. Coordinates refer to the actual render surface;
 * timestamp is monotonic nanoseconds. Destroy invalidates all event handles. */
int armr_input_queue_create_v1(const ArmrRtRuntime*, uint64_t*, char*, size_t);
void armr_input_queue_destroy_v1(const ArmrRtRuntime*, uint64_t);
/* Terminal process-exit cancellation, called before waiting on workers. */
void armr_input_queue_cancel_v1(const ArmrRtRuntime*);
int armr_input_queue_motion_v1(const ArmrRtRuntime*, uint64_t, int32_t, float, float, int64_t, char*, size_t);
int armr_input_queue_key_v1(const ArmrRtRuntime*, uint64_t, int32_t, int32_t, int64_t, char*, size_t);
#ifdef __cplusplus
}
#endif
#endif
