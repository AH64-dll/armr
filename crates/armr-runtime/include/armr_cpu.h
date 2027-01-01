#ifndef ARMR_CPU_H
#define ARMR_CPU_H

#include "armr_runtime.h"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct ArmrImportStats {
    uint64_t invocations;
    uint64_t wall_time_ns;
    uint64_t max_wall_time_ns;
    uint64_t over_1ms_invocations;
    uint64_t over_1ms_wall_time_ns;
    uint64_t successful_nanosleep_requests;
    uint64_t nanosleep_requested_total_ns;
    uint64_t nanosleep_requested_max_ns;
    uint8_t nanosleep_requested_accumulation_valid;
} ArmrImportStats;
uint64_t armr_cpu_host_counter_ns_v1(void);
void armr_cpu_elapsed(ArmrImportStats*, uint64_t);
void armr_cpu_sleep(ArmrImportStats*, uint64_t, uint64_t, uint64_t);

typedef struct ArmrProcessors ArmrProcessors;
ArmrProcessors* armr_processors_create(size_t);
void armr_processors_destroy(ArmrProcessors*);
size_t armr_processors_acquire(const ArmrProcessors*);
void armr_processors_release(const ArmrProcessors*, size_t, void*, void (*)(void*, size_t));

typedef struct ArmrProfile ArmrProfile;
enum ArmrProfileQuery { ARMR_PROFILE_LOADED, ARMR_PROFILE_OWNER, ARMR_PROFILE_READY, ARMR_PROFILE_INITIALIZER_COUNT, ARMR_PROFILE_CLOSED };
// advance=0 queries the current committed stage. UINT32_MAX refuses;
// positive stages may only be committed in order by the profile owner.
enum ArmrProfileShutdownStage {
    ARMR_PROFILE_ACTIVE = 0, ARMR_PROFILE_FINALIZED, ARMR_PROFILE_QUIESCED,
    ARMR_PROFILE_DETACHED, ARMR_PROFILE_FINISHED
};
uint32_t armr_profile_shutdown_stage(const ArmrProfile*, uint32_t process_exit, uint32_t advance);
enum ArmrProfileStep { ARMR_PROFILE_LOADING, ARMR_PROFILE_ATTACH, ARMR_PROFILE_INITIALIZE, ARMR_PROFILE_MAIN, ARMR_PROFILE_FINALIZE, ARMR_PROFILE_EXIT };
typedef int (*ArmrProfileCall)(void*, uint32_t, size_t, uint64_t, uint64_t,
                               uint64_t, ArmrRtText, void*);
int armr_profile_session(const ArmrProfile*, uint64_t, int, void*,
                         void* (*)(void*, int), int (*)(void*, void*), void (*)(void*));
void armr_profile_forget(const ArmrProfile*, uint64_t, int);
ArmrProfile* armr_profile_create(void);
void armr_profile_destroy(ArmrProfile*);
size_t armr_profile_query(const ArmrProfile*, uint32_t);
int armr_profile_step(const ArmrProfile*, uint32_t, const uint64_t*, size_t,
                      const ArmrRtRuntime*, void*, ArmrProfileCall, ArmrRtText);

typedef struct ArmrArgument {
    uint8_t kind;
    uint64_t bits[2];
} ArmrArgument;
typedef struct ArmrCpuSnapshot {
    uint64_t x[31], sp, base, top;
} ArmrCpuSnapshot;
void armr_cpu_describe(const ArmrCpuSnapshot*, const ArmrHeap*, const ArmrGraph*,
                       const ArmrRegistry*, uint32_t, uint64_t, ArmrRtText, void*);
typedef struct ArmrFrame {
    uint64_t x[8];
    uint64_t v[8][2];
    uint64_t sp;
} ArmrFrame;
typedef struct ArmrBudget {
    uint64_t executed, remaining, slice;
} ArmrBudget;
typedef int (*ArmrCpuStep)(void*, uint32_t, uint64_t*);
enum ArmrCpuAction { ARMR_RUN, ARMR_RESUME, ARMR_INTER_SLICE };
enum ArmrCpuStop { ARMR_STOP, ARMR_BREAKPOINT, ARMR_YIELD };
int armr_cpu_drive(ArmrBudget*, uint64_t, uint64_t, int, void*, ArmrCpuStep);
void armr_cpu_charge(ArmrBudget*, uint64_t);
void armr_cpu_sample(void*, size_t, const uint64_t*, const uint64_t*);
int armr_cpu_stage(const ArmrHeap*, const ArmrArgument*, size_t, uint64_t,
                   size_t, ArmrFrame*, char*, size_t);
typedef struct ArmrSessionMapping ArmrSessionMapping;
ArmrSessionMapping* armr_cpu_mapping_create(void);
void armr_cpu_mapping_destroy(ArmrSessionMapping*);
uint32_t armr_cpu_mapping_read(ArmrSessionMapping*,const ArmrGraph*,const ArmrHeap*,uint64_t,void*,size_t);
uint32_t armr_cpu_mapping_write(ArmrSessionMapping*,const ArmrGraph*,const ArmrHeap*,uint64_t,const void*,size_t);
/* Fused checked transfer; mapping may be NULL. A mapped module success is 3,
 * as in the checked module fallback, not a heap-validation counter. */
uint32_t armr_cpu_fast_read(ArmrSessionMapping*,const ArmrHeap*,const ArmrGraph*,uint64_t,void*,size_t,ArmrHeapCache*);
uint32_t armr_cpu_fast_write(ArmrSessionMapping*,const ArmrHeap*,const ArmrGraph*,uint64_t,const void*,size_t,ArmrHeapCache*);
uint32_t armr_cpu_read(const ArmrHeap*, const ArmrGraph*, uint64_t, void*, size_t, ArmrHeapCache*, uint64_t*);
uint32_t armr_cpu_write(const ArmrHeap*, const ArmrGraph*, uint64_t, const void*, size_t, ArmrHeapCache*);
/* Opt-in single checked transfer, ways is exactly one or two. Stats may be
 * null; otherwise exclusive lifetime validation outcomes, not transfer data. */
uint32_t armr_cpu_read_pair(const ArmrHeap*, const ArmrGraph*, uint64_t, void*, size_t, ArmrHeapCachePair*, uint32_t, ArmrHeapCachePairStats*);
uint32_t armr_cpu_write_pair(const ArmrHeap*, const ArmrGraph*, uint64_t, const void*, size_t, ArmrHeapCachePair*, uint32_t, ArmrHeapCachePairStats*);
int armr_cpu_clear(const ArmrHeap*, uint64_t, uint64_t);
uint8_t armr_cpu_category(const char*, size_t, uint64_t, uint64_t);

#ifdef __cplusplus
}
#endif
#endif
