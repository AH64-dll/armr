#pragma once
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrRenderNames ArmrRenderNames;
enum {
    ARMR_PIPELINE_GEN,ARMR_PIPELINE_DELETE,ARMR_PIPELINE_IS,ARMR_PIPELINE_BIND,
    ARMR_PIPELINE_STAGES,ARMR_PIPELINE_ACTIVE,ARMR_PIPELINE_VALIDATE,
    ARMR_PIPELINE_GET,ARMR_PIPELINE_LOG,ARMR_PIPELINE_CREATE
};
#define ARMR_PIPELINE_BAD_MEMORY UINT32_MAX
typedef struct ArmrPipelineDriverCall {
    uint64_t args[8];
    const void* input;
    void* output;
    int32_t* written;
    uint64_t* result;
} ArmrPipelineDriverCall;
typedef uint32_t(*ArmrPipelineDriver)(void*,uint32_t,const ArmrPipelineDriverCall*);
typedef int32_t(*ArmrPipelineRead)(void*,uint64_t,void*,size_t);
typedef int32_t(*ArmrPipelineWrite)(void*,uint64_t,const void*,size_t);
typedef int32_t(*ArmrPipelineLength)(void*,uint64_t,size_t,size_t*);
const char* armr_pipeline_name_v1(uint32_t);
uint32_t armr_pipeline_dispatch_v1(ArmrRenderNames*,uint64_t,uint32_t,const uint64_t*,uint64_t*,
    void*,ArmrPipelineDriver,ArmrPipelineRead,ArmrPipelineWrite,ArmrPipelineLength);
#ifdef __cplusplus
}
#endif
