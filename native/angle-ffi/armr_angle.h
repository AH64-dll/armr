// SPDX-License-Identifier: MIT
#ifndef ARMR_ANGLE_H
#define ARMR_ANGLE_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
#define ARMR_ANGLE_ABI 1u
enum armr_angle_status {
    ARMR_GFX_OK=0, ARMR_GFX_BAD_ARGUMENT=1, ARMR_GFX_NOT_CURRENT=2,
    ARMR_GFX_EGL_ERROR=3, ARMR_GFX_GL_ERROR=4, ARMR_GFX_PACK_STATE=5,
    ARMR_GFX_BOUND=6, ARMR_GFX_NOT_FRAMEBUFFER_ZERO=7, ARMR_GFX_INCOMPLETE_FBO=8, ARMR_GFX_MULTISAMPLE_READBACK=9
};
// Host-only borrowed identifiers; never transmit these to a guest. Only use on
// the thread with this exact current EGL context and draw/read surface pair.
typedef struct armr_angle_view_v1 {
    uintptr_t display, context, surface;
} armr_angle_view_v1;
typedef struct armr_angle_extent_v1 { uint32_t width,height; } armr_angle_extent_v1;
uint32_t armr_angle_abi_version(void);
int32_t armr_angle_capture_current(armr_angle_view_v1 *view);
int32_t armr_angle_extent(const armr_angle_view_v1 *view, armr_angle_extent_v1 *extent);
// Copies exactly width*height*4 RGBA8 bytes, first row is the bottom row.
// Requires default read framebuffer and no PBO/skip/reversed-row pack state. Scalar alignment is preserved. Call on the
// owning host's GL command boundary (after guest errors have been captured).
int32_t armr_angle_read_rgba8(const armr_angle_view_v1 *view, uint8_t *dst, size_t len);
/* Tight native reads; describe returns actual guest GL_PACK_ALIGNMENT. Only
   in-surface RGBA8/default framebuffer with neutral skip/PBO layout is admitted. */
typedef struct armr_pixel_api_v1 {
  uint32_t version,size;
  int32_t (*layout)(const armr_angle_view_v1*,const uint32_t rect[4],uint32_t *alignment);
  int32_t (*copy)(const armr_angle_view_v1*,const uint32_t rect[4],uint8_t*,size_t);
} armr_pixel_api_v1;
const armr_pixel_api_v1 *armr_gl_get_pixel_api_v1(void);
/* v2 uses the same function layout with a SEVEN-word request: x,y,w,h,
   expected native FBO, owned attachment width,height. FBO zero queries EGL
   dimensions directly. v1 still consumes four words only. */
const armr_pixel_api_v1 *armr_gl_get_pixel_api_v2(void);
int32_t armr_angle_swap(const armr_angle_view_v1 *view);
// Host can give this table to Rust; no global symbol lookup or implicit search paths.
typedef struct armr_angle_api_v1 {
    uint32_t abi_version, struct_size;
    int32_t (*capture_current)(armr_angle_view_v1 *);
    int32_t (*extent)(const armr_angle_view_v1 *, armr_angle_extent_v1 *);
    int32_t (*read_rgba8)(const armr_angle_view_v1 *, uint8_t *, size_t);
    int32_t (*swap)(const armr_angle_view_v1 *);
} armr_angle_api_v1;
const armr_angle_api_v1 *armr_angle_get_api_v1(void);
#ifdef __cplusplus
}
#endif
#endif
