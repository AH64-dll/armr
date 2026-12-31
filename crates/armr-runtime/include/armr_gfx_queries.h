#ifndef ARMR_GFX_QUERIES_H
#define ARMR_GFX_QUERIES_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
enum {
    ARMR_QUERY_GEN=0, ARMR_QUERY_DELETE=1, ARMR_QUERY_IS=2,
    ARMR_QUERY_BEGIN=3, ARMR_QUERY_END=4, ARMR_QUERY_INFO=5, ARMR_QUERY_OBJECT=6
};
#define ARMR_QUERY_BAD_MEMORY UINT32_MAX
// Driver operations act on the *current* GLES context's query namespace.
typedef uint32_t (*ArmrQueryDriverFn)(void*,uint32_t op,uint32_t a,uint32_t b,void*,size_t);
typedef int32_t (*ArmrQueryReadFn)(void*,uint64_t,void*,size_t);
typedef int32_t (*ArmrQueryWriteFn)(void*,uint64_t,const void*,size_t);
const char* armr_query_name_v1(uint32_t op);
// Write callback with null data verifies writable guest memory without writing.
uint32_t armr_query_dispatch_v1(uint32_t op,uint32_t a,uint32_t b,uint64_t guest,
    uint64_t* result,void* ctx,ArmrQueryDriverFn driver,ArmrQueryReadFn read,ArmrQueryWriteFn write);
// Transform feedback shares bounded object-name lists with query objects.
// Ops: gen, delete, is, bind, begin, end, pause, resume.
const char* armr_feedback_name_v1(uint32_t op);
uint32_t armr_feedback_dispatch_v1(uint32_t op,uint32_t a,uint32_t b,uint64_t guest,
    uint64_t* result,void* ctx,ArmrQueryDriverFn driver,ArmrQueryReadFn read,ArmrQueryWriteFn write);
typedef uint32_t (*ArmrVaryingsDriverFn)(void*,uint32_t program,int32_t count,
    const char* const* names,uint32_t buffer_mode);
uint32_t armr_feedback_varyings_v1(uint32_t program,int32_t count,uint64_t guest_names,
    uint32_t buffer_mode,void* ctx,ArmrVaryingsDriverFn driver,ArmrQueryReadFn read);
#ifdef __cplusplus
}
#endif
#endif
