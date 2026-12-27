/* Bounded byte sizing for ordinary, uncompressed GLES3 texture transfers.
 * Scalars only: no guest or host address crosses this ABI. */
#ifndef ARMR_GFX_UNPACK_H
#define ARMR_GFX_UNPACK_H
#include <stdint.h>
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
#ifdef __cplusplus
}
#endif
#endif
