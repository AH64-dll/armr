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
typedef struct ArmrAAudioWork {
    uint64_t stream, function, user, generation;
    uint32_t frames, bytes; /* error ticket: frames=0, bytes=absolute AAudio error */
} ArmrAAudioWork;
typedef struct ArmrAAudioApi {
    size_t size, count;
    const char* (*name)(size_t);
    ArmrAAudioSession* (*open)(void);
    /* Cancel outstanding operations before closing and joining callers. */
    void (*cancel)(const ArmrAAudioSession*);
    void (*close)(ArmrAAudioSession*);
    int64_t (*dispatch)(const ArmrAAudioSession*, size_t, const uint64_t*,
                        const ArmrAAudioMemory*);
    /* Optional tail: inspect size before use. The old blocking-write ABI remains valid.
       Only the host's managed guest worker may own a pending work ticket. */
    void (*enable_callbacks)(const ArmrAAudioSession*);
    int32_t (*is_callback)(const ArmrAAudioSession*,uint64_t);
    int32_t (*next_callback)(const ArmrAAudioSession*,uint64_t last_stream,ArmrAAudioWork*);
    void (*finish_callback)(const ArmrAAudioSession*,const ArmrAAudioWork*,int64_t result,const uint8_t*,size_t);
    /* Optional second tail. Only enabled hosts may receive error tickets. */
    void (*enable_errors)(const ArmrAAudioSession*);
    int32_t (*builder_needs_monitor)(const ArmrAAudioSession*,uint64_t);
} ArmrAAudioApi;
const ArmrAAudioApi* armr_aaudio_get_api(uint32_t version);
#ifdef __cplusplus
}
#endif
#endif
