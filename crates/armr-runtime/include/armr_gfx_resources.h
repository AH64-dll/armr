#ifndef ARMR_GFX_RESOURCES_H
#define ARMR_GFX_RESOURCES_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
enum {
    ARMR_RESOURCE_LAYER=0, ARMR_RESOURCE_MULTISAMPLE=1, ARMR_RESOURCE_IS_VAO=2,
    ARMR_RESOURCE_BUFFER_IV=3, ARMR_RESOURCE_BUFFER_I64V=4
};
#define ARMR_RESOURCE_BAD_MEMORY UINT32_MAX
typedef uint32_t (*ArmrResourceDriverFn)(void*,uint32_t op,const uint32_t* args,void* out);
typedef int32_t (*ArmrResourceWriteFn)(void*,uint64_t,const void*,size_t);
const char* armr_resource_name_v1(uint32_t op);
uint32_t armr_resource_dispatch_v1(uint32_t op,const uint64_t* guest_args,uint64_t* result,
    void* ctx,ArmrResourceDriverFn driver,ArmrResourceWriteFn write);
#ifdef __cplusplus
}
#endif
#endif
