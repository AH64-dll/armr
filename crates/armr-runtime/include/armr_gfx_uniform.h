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
#ifdef __cplusplus
}
static_assert(sizeof(ArmrGlesUniformArgsV1) == 56 && alignof(ArmrGlesUniformArgsV1) == 8);
#endif
#endif
