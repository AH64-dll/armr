#ifndef ARMR_NATIVE_AAUDIO_H
#define ARMR_NATIVE_AAUDIO_H
#include <stdint.h>
#include <stddef.h>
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

/* Native owns the JIT/heap; Rust owns worker admission, attachment handshake,
 * OS thread and join. The entry's borrowed cookie does not escape its call. */
typedef struct ArmrAudioWorker ArmrAudioWorker;
typedef void (*ArmrAudioWorkerEntry)(void*, const void*);
ArmrAudioWorker* armr_aaudio_worker_new_v1(void);
int32_t armr_aaudio_worker_start_v1(const ArmrAudioWorker*, void*, ArmrAudioWorkerEntry);
void armr_aaudio_worker_ready_v1(const void*);
void armr_aaudio_worker_seal_v1(const ArmrAudioWorker*);
void armr_aaudio_worker_join_v1(const ArmrAudioWorker*);
void armr_aaudio_worker_free_v1(ArmrAudioWorker*);

typedef struct ArmrAAudioWork ArmrAAudioWork;
typedef struct ArmrAAudioPumpHostV1 {
    void* context;
    int32_t (*next)(void*, uint64_t, ArmrAAudioWork*);
    void (*finish)(void*, const ArmrAAudioWork*, int64_t, const uint8_t*, size_t);
    uint64_t (*allocate)(void*, size_t);
    void (*release)(void*, uint64_t);
    int32_t (*clear)(void*, uint64_t, size_t);
    int32_t (*read)(void*, uint64_t, uint8_t*, size_t);
    int32_t (*invoke)(void*, uint64_t, const uint64_t*, uint64_t*, int32_t);
} ArmrAAudioPumpHostV1;
int32_t armr_aaudio_pump_run_v1(const ArmrAAudioPumpHostV1*);
/* session_token is an opaque stable identity until the worker has joined. */
int32_t armr_aaudio_pump_run_v2(const ArmrAAudioPumpHostV1*, const void* session_token);
enum {
    ARMR_AAUDIO_START = 1, ARMR_AAUDIO_OPEN = 2,
    ARMR_AAUDIO_CLOSE = 4, ARMR_AAUDIO_ERROR_BLOCKED = 8,
    ARMR_AAUDIO_FLUSH = 16
};
uint32_t armr_aaudio_import_flags_v1(const char* name);
int32_t armr_aaudio_callback_blocked_v1(const void* session_token, uint32_t operation);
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
