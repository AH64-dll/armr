/* ARMR A1 incremental bridge. 64-bit x86 host C ABI, little-endian AArch64 guest.
 * This is NOT an ABI for guest-loaded libraries. All pointers are host-owned.
 * No function may unwind. All borrowed buffers expire when the call returns. */
#ifndef ARMR_CPU_H
#define ARMR_CPU_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct armr_cpu_session armr_cpu_session;
#define ARMR_CPU_ABI_V1 1u
#define ARMR_CPU_MAX_ARGS 4096u
#define ARMR_CPU_OK 0u
#define ARMR_CPU_BAD_INPUT 1u
#define ARMR_CPU_GUEST_FAILURE 2u
#define ARMR_CPU_HOST_FAILURE 3u
#define ARMR_CPU_GPR 0u
#define ARMR_CPU_F32 1u
#define ARMR_CPU_F64 2u
#define ARMR_CPU_VECTOR128 3u
typedef struct armr_cpu_arg_v1 {
    uint32_t kind, reserved;
    uint64_t lo, hi;
} armr_cpu_arg_v1;
typedef struct armr_cpu_result_v1 {
    uint64_t x0, v0_lo, v0_hi;
    char diagnostic[256]; /* NUL-terminated; truncated text is diagnostic only */
} armr_cpu_result_v1;
typedef struct armr_cpu_api_v1 {
    uint32_t version, size;
    uint32_t (*call)(armr_cpu_session*, uint64_t pc, uint64_t budget,
                     const armr_cpu_arg_v1*, uint32_t argc, armr_cpu_result_v1*);
    /* The native owner guarantees that the session is still alive. */
    uint32_t (*request_halt)(armr_cpu_session*);
} armr_cpu_api_v1;
const armr_cpu_api_v1* armr_cpu_get_api(uint32_t requested_version);
#ifdef __cplusplus
}
namespace isomr { class Aarch64GuestSession; }
namespace armr {
// Native owner retains session and all transitive dependencies for all calls.
// Serialize budget + call with all other clients; only request_halt may race.
armr_cpu_session* borrow_legacy_session(isomr::Aarch64GuestSession&) noexcept;
}
#endif
#endif
