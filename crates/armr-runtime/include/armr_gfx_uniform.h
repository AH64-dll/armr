// AAPCS64 GLES uniform setters. All values are low 32-bit register words
// except for the 64-bit guest array address in the appropriate X register.
#ifndef ARMR_GFX_UNIFORM_H
#define ARMR_GFX_UNIFORM_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrGlesUniformArgsV1 {
    uint64_t x[5];
    uint32_t s[4]; // low word of v0..v3, preserving float bit patterns
} ArmrGlesUniformArgsV1;
enum { ARMR_UNIFORM_FLOAT=0, ARMR_UNIFORM_INT=1, ARMR_UNIFORM_UINT=2, ARMR_UNIFORM_MATRIX=3 };
#define ARMR_UNIFORM_BAD_MEMORY UINT32_MAX
// Rust owns the names, arity and register/array marshalling. The native
// callback calls the typed GLES entry point synchronously (values temporary).
typedef uint32_t (*ArmrUniformDriverFn)(void*, uint32_t kind, uint32_t columns,
    uint32_t rows, int32_t location, int32_t count, uint32_t transpose, const void*);
// 0 on copied bytes, a GL error for invalid driver state, BAD_MEMORY for an inaccessible guest address.
typedef uint32_t (*ArmrUniformMemoryFn)(void*, uint64_t, void*, size_t);
// NULL marks one past the last supported setter.
const char* armr_uniform_name_v1(uint32_t index);
uint32_t armr_uniform_dispatch_v1(uint32_t index, const ArmrGlesUniformArgsV1* args,
    void* ctx, ArmrUniformDriverFn driver, ArmrUniformMemoryFn read);
typedef struct ArmrGlesProgramUniformArgsV1 {
    uint64_t x[6];
    uint32_t s[4];
} ArmrGlesProgramUniformArgsV1;
typedef uint32_t (*ArmrProgramUniformDriverFn)(void*,uint32_t program,uint32_t kind,
    uint32_t columns,uint32_t rows,int32_t location,int32_t count,uint32_t transpose,const void*);
const char* armr_program_uniform_name_v1(uint32_t index);
uint32_t armr_program_uniform_dispatch_v1(uint32_t index,const ArmrGlesProgramUniformArgsV1* args,
    void* ctx,ArmrProgramUniformDriverFn driver,ArmrUniformMemoryFn read);

#ifdef __cplusplus
}
static_assert(sizeof(ArmrGlesProgramUniformArgsV1) == 64);
static_assert(sizeof(ArmrGlesUniformArgsV1) == 56 && alignof(ArmrGlesUniformArgsV1) == 8);
#endif

// Driver operations for reflection: program iv, active uniform metadata,
// location lookup, float/int/uint values, block iv, block name, active attribute.
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrUniformMetaV1 { int32_t length, count; uint32_t type; } ArmrUniformMetaV1;
typedef uint32_t (*ArmrUniformQueryFn)(void*, uint32_t op, uint32_t program,
    uint32_t arg1, uint32_t arg2, void* data, size_t capacity, ArmrUniformMetaV1*);
typedef int32_t (*ArmrUniformWriteFn)(void*, uint64_t, const void*, size_t);
/* For write, NULL data means verify writable address range. */
uint32_t armr_uniform_query_v1(uint32_t kind, uint32_t program, int32_t location,
    uint64_t output, void* ctx, ArmrUniformQueryFn driver, ArmrUniformWriteFn write);
uint32_t armr_uniform_active_v1(uint32_t kind, uint32_t program, uint32_t index,
    int32_t capacity, const uint64_t* outputs, void* ctx,
    ArmrUniformQueryFn driver, ArmrUniformWriteFn write);
uint32_t armr_uniform_blockiv_v1(uint32_t program, uint32_t index, uint32_t pname,
    uint64_t output, void* ctx, ArmrUniformQueryFn driver, ArmrUniformWriteFn write);
#ifdef __cplusplus
}
static_assert(sizeof(ArmrUniformMetaV1)==12 && alignof(ArmrUniformMetaV1)==4);
#endif

#endif // ARMR_GFX_UNIFORM_H
