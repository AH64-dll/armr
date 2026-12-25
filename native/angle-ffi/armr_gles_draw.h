// SPDX-License-Identifier: MIT
#ifndef ARMR_GLES_DRAW_H
#define ARMR_GLES_DRAW_H
#include "armr_angle.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct armr_gl_draw_api_v1 {
    uint32_t version, size;
    /* All pointers are host-owned and valid for the synchronous call only.
       Arguments contain GL names and bounded byte offsets, never guest pointers. */
    int32_t (*execute)(const armr_angle_view_v1 *,uint32_t opcode,const uint32_t args[6],
                       const uint8_t *bytes,size_t len,uint32_t *value,uint32_t *gl_error);
} armr_gl_draw_api_v1;
const armr_gl_draw_api_v1 *armr_gl_get_draw_api_v1(void);
int armr_gl_vao_supported(void);
int armr_gl_instanced_supported(void);
#ifdef __cplusplus
}
#endif
#endif
