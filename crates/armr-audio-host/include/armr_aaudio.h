#ifndef ARMR_AAUDIO_H
#define ARMR_AAUDIO_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/* Optional extension to armr_audio_host v1. A session belongs to one guest.
 * Guest addresses never point into the host. A call borrows its four register
 * arguments, memory vtable and context until the synchronous call returns. */
typedef struct ArmrAAudioSession ArmrAAudioSession;
typedef struct ArmrAAudioMemory {
    void* context;
    int32_t (*read)(void*, uint64_t, uint8_t*, size_t);
    int32_t (*write)(void*, uint64_t, const uint8_t*, size_t);
} ArmrAAudioMemory;
typedef struct ArmrAAudioApi {
    size_t size, count;
    const char* (*name)(size_t);
    ArmrAAudioSession* (*open)(void);
    /* Cancel outstanding operations before closing and joining callers. */
    void (*cancel)(const ArmrAAudioSession*);
    void (*close)(ArmrAAudioSession*);
    int64_t (*dispatch)(const ArmrAAudioSession*, size_t, const uint64_t*,
                        const ArmrAAudioMemory*);
} ArmrAAudioApi;
const ArmrAAudioApi* armr_aaudio_get_api(uint32_t version);
#ifdef __cplusplus
}
#endif
#endif
