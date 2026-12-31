#ifndef ARMR_GFX_COMPUTE_H
#define ARMR_GFX_COMPUTE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
enum {
    ARMR_COMPUTE_DISPATCH=0, ARMR_COMPUTE_INDIRECT=1, ARMR_COMPUTE_BIND_IMAGE=2,
    ARMR_COMPUTE_BARRIER=3, ARMR_COMPUTE_BARRIER_REGION=4,
    ARMR_COMPUTE_INTERFACE_IV=5, ARMR_COMPUTE_RESOURCE_INDEX=6,
    ARMR_COMPUTE_RESOURCE_LOCATION=7, ARMR_COMPUTE_RESOURCE_NAME=8,
    ARMR_COMPUTE_RESOURCE_IV=9
};
#define ARMR_COMPUTE_BAD_MEMORY UINT32_MAX
// Synchronous, typed native call: args contains only narrowed scalar GL
// arguments and a full-width signed indirect buffer offset. All pointer
// fields refer to bounded Rust-owned scratch, never to guest addresses.
typedef struct ArmrComputeCallV1 {
    uint64_t args[8];
    const char* name;
    const uint32_t* properties;
    void* output;
    int32_t* written;
} ArmrComputeCallV1;
typedef uint32_t (*ArmrComputeDriverFn)(void*,uint32_t,const ArmrComputeCallV1*);
typedef int32_t (*ArmrComputeReadFn)(void*,uint64_t,void*,size_t);
// data==NULL validates writable guest extent, without modifying it.
typedef int32_t (*ArmrComputeWriteFn)(void*,uint64_t,const void*,size_t);
const char* armr_compute_name_v1(uint32_t op);
uint32_t armr_compute_dispatch_v1(uint32_t op,const uint64_t* guest_args,uint64_t* result,
    void* ctx,ArmrComputeDriverFn driver,ArmrComputeReadFn read,ArmrComputeWriteFn write);
#ifdef __cplusplus
}
#endif
#endif
