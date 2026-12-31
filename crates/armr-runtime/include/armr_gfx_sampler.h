#ifndef ARMR_GFX_SAMPLER_H
#define ARMR_GFX_SAMPLER_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
enum {
    ARMR_SAMPLER_GEN=0, ARMR_SAMPLER_DELETE=1, ARMR_SAMPLER_BIND=2, ARMR_SAMPLER_IS=3,
    ARMR_SAMPLER_I=4, ARMR_SAMPLER_F=5, ARMR_SAMPLER_IV=6, ARMR_SAMPLER_FV=7,
    ARMR_SAMPLER_GET_IV=8, ARMR_SAMPLER_GET_FV=9,
    ARMR_SAMPLER_IIV=10, ARMR_SAMPLER_IUIV=11,
    ARMR_SAMPLER_GET_IIV=12, ARMR_SAMPLER_GET_IUIV=13
};
#define ARMR_SAMPLER_BAD_MEMORY UINT32_MAX
typedef struct ArmrSamplers ArmrSamplers;
typedef uint32_t (*ArmrSamplerDriverFn)(uint32_t,const uint32_t*,void*);
typedef int32_t (*ArmrSamplerReadFn)(void*,uint64_t,void*,size_t);
// NULL data probes the guest's writable range without writing it.
typedef int32_t (*ArmrSamplerWriteFn)(void*,uint64_t,const void*,size_t);
ArmrSamplers* armr_samplers_new_v1(void);
void armr_samplers_drop_v1(ArmrSamplers*);
void armr_samplers_forget_v1(ArmrSamplers*);
const char* armr_sampler_name_v1(uint32_t op);
uint32_t armr_sampler_dispatch_v1(ArmrSamplers*,uint32_t,const uint64_t*,uint64_t v0,
    uint64_t*,void*,ArmrSamplerDriverFn,ArmrSamplerReadFn,ArmrSamplerWriteFn);
#ifdef __cplusplus
}
#endif
#endif
