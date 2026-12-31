/* Bounded byte sizing for ordinary, uncompressed GLES3 texture transfers.
 * Scalars only: no guest or host address crosses this ABI. */
#ifndef ARMR_GFX_UNPACK_H
#define ARMR_GFX_UNPACK_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrUnpack3dV1 {
    int32_t width, height, depth;
    uint32_t format, type;
    int32_t alignment, row_length, image_height, skip_pixels, skip_rows, skip_images;
} ArmrUnpack3dV1;
#ifdef __cplusplus
static_assert(sizeof(ArmrUnpack3dV1) == 44 && alignof(ArmrUnpack3dV1) == 4,
              "unexpected unpack ABI packing");
#endif
/* Byte span from the original pointer through the last actual texel.
 * Zero for a valid empty transfer. UINT64_MAX for unsupported/oversized input. */
uint64_t armr_gles_unpack3d_bytes_v1(ArmrUnpack3dV1 input);
/* Dispatch a synchronous packed read. `shape` describes a single image.
 * The caller provides a host driver callback and a guest address-space
 * callback (bytes==NULL: verify writability, else copy). No guest address
 * is ever used as a host pointer; only a bound PBO can consume an offset.
 * Return: GL_NO_ERROR / GL error / ARMR_GLES_BAD_GUEST_MEMORY. */
#define ARMR_GLES_BAD_GUEST_MEMORY UINT32_MAX
typedef uint32_t (*ArmrGlesReadFn)(void*, uint8_t*, uint64_t pbo_offset, uint32_t pbo);
typedef int32_t (*ArmrGlesGuestWriteFn)(void*, uint64_t guest, const uint8_t*, size_t);
uint32_t armr_gles_read_pixels_v1(ArmrUnpack3dV1 shape, uint64_t guest, uint32_t pbo,
                                   void* ctx, ArmrGlesReadFn read, ArmrGlesGuestWriteFn write);
/* Alignment is universal; optional pnames are validated by the active
 * driver, so ES2 extension probes retain the correct INVALID_ENUM. */
uint32_t armr_gles_store_value_error_v1(uint32_t pname, int32_t value);
/* Ordinary texture upload: host driver receives temporary packed bytes,
 * or a separate offset in PBO mode. Null data with zero bytes is allocation
 * or an empty upload. Driver callback may not retain temporary storage. */
typedef uint32_t (*ArmrGlesUploadFn)(void*, const uint8_t*, size_t, uint64_t offset, uint32_t pbo);
typedef int32_t (*ArmrGlesReadGuestFn)(void*, uint64_t, void*, size_t);
uint32_t armr_gles_upload_pixels_v1(ArmrUnpack3dV1 shape, uint64_t guest,
    uint32_t pbo, uint32_t nullable, void* ctx, ArmrGlesUploadFn driver, ArmrGlesReadGuestFn read);
int32_t armr_gles_internal_format_v1(int32_t legacy_or_format);
int32_t armr_gles_implicit_format_v1(uint32_t format, uint32_t type);
#ifdef __cplusplus
}
#endif
#endif
