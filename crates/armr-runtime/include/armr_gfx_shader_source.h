#ifndef ARMR_GFX_SHADER_SOURCE_H
#define ARMR_GFX_SHADER_SOURCE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
/* All callbacks are synchronous. No guest pointers ever reach the GL driver. */
typedef int32_t (*ArmrShaderRead)(void*, uint64_t, void*, size_t);
typedef int32_t (*ArmrShaderLength)(void*, uint64_t, size_t, uint64_t*);
typedef int32_t (*ArmrShaderSubmit)(void*, uint32_t, int32_t, const char* const*, const int32_t*, size_t);
enum { ARMR_SRC_OK=0, ARMR_SRC_COUNT=1, ARMR_SRC_STRINGS=2, ARMR_SRC_LENGTHS=3,
       ARMR_SRC_NULL=4, ARMR_SRC_LIMIT=5, ARMR_SRC_READ=6, ARMR_SRC_OOM=7, ARMR_SRC_DRIVER=8, ARMR_SRC_SCAN=9 };
uint32_t armr_shader_source_v1(uint32_t, int32_t, uint64_t, uint64_t, void*,
                              ArmrShaderRead, ArmrShaderLength, ArmrShaderSubmit);
typedef int32_t (*ArmrShaderWrite)(void*, uint64_t, const void*, size_t);
typedef int32_t (*ArmrShaderFetchNames)(void*, int32_t, uint32_t*, int32_t*);
uint32_t armr_attached_shader_names_v1(int32_t, int32_t, uint64_t, uint64_t, void*,
                                       ArmrShaderWrite, ArmrShaderFetchNames);
typedef int32_t (*ArmrShaderFetch)(void*, int32_t, char*, int32_t*);
uint32_t armr_shader_text_v1(int32_t, int32_t, uint32_t, uint64_t, uint64_t, void*,
                             ArmrShaderWrite, ArmrShaderFetch);
#ifdef __cplusplus
}
#endif
#endif
