/* A1/A2 checked single-core path. Host API, not exported to guest code. */
#ifndef ARMR_OWNED_H
#define ARMR_OWNED_H
#include <stdint.h>
#if defined(_WIN32) && defined(ARMR_BUILDING_OWNED)
#define ARMR_OWNED_API __declspec(dllexport)
#else
#define ARMR_OWNED_API
#endif
#ifdef __cplusplus
extern "C" {
#endif
typedef struct armr_owned_cpu armr_owned_cpu;
typedef struct armr_monitor_group armr_monitor_group;
typedef struct armr_callbacks_v1 {
    uint32_t version, size;
    void* user;
    /* read/fetch (0/1) and write must validate complete range. Return 0 on success. */
    uint32_t (*read)(void*,uint32_t fetch,uint64_t,uint8_t*,uint32_t);
    uint32_t (*write)(void*,uint64_t,const uint8_t*,uint32_t);
    /* CAS: 0=swapped, 1=value mismatch, else fault; no non-atomic read/check/write. */
    uint32_t (*cas)(void*,uint64_t,const uint8_t*,const uint8_t*,uint32_t);
    uint32_t (*cancelled)(void*);
    uint64_t (*counter_ns)(void*);
} armr_callbacks_v1;
typedef struct armr_regs_v1 {
    uint64_t x[31], v[32][2], sp, pc, thread_pointer;
    uint32_t pstate, fpcr, fpsr, reserved;
} armr_regs_v1;
typedef struct armr_exit_v1 {
    uint32_t reason, detail;
    uint64_t address, ticks;
} armr_exit_v1;
#define ARMR_EXIT_BUDGET 1u
#define ARMR_EXIT_SVC 2u
#define ARMR_EXIT_FAULT 3u
#define ARMR_EXIT_EXCEPTION 4u
#define ARMR_EXIT_UNSUPPORTED 5u
#define ARMR_EXIT_CANCELLED 6u
/* All retained callbacks + userdata must live until destroy. Serial owner thread
 * only. Callbacks must not panic, throw, re-enter, modify code, or destroy CPU. */
ARMR_OWNED_API armr_owned_cpu* armr_owned_create_v1(const armr_callbacks_v1*);
/* Optional explicit monitor shared between processors of one guest address space.
 * Serialize their run calls and host-memory changes; each processor keeps its
 * creating thread. Live children retain their monitor after group destruction. */
ARMR_OWNED_API armr_monitor_group* armr_monitor_create_v1(uint32_t capacity);
ARMR_OWNED_API void armr_monitor_destroy_v1(armr_monitor_group*);
ARMR_OWNED_API armr_owned_cpu* armr_owned_create_group_v1(armr_monitor_group*,const armr_callbacks_v1*);
ARMR_OWNED_API uint32_t armr_owned_run_v1(armr_owned_cpu*,armr_regs_v1*,uint64_t budget,uint32_t invalidate,armr_exit_v1*);
ARMR_OWNED_API void armr_owned_destroy_v1(armr_owned_cpu*);
#ifdef __cplusplus
}
#endif
#endif
