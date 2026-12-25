#ifndef ARMR_GLES_INFO_H
#define ARMR_GLES_INFO_H
#include "armr_angle.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct armr_gl_info_api_v1{
 uint32_t version,size;
 /* word/count queries encoded little-endian; log bytes include a terminating NUL if cap>0. */
 int32_t (*read)(const armr_angle_view_v1*,uint32_t op,uint32_t key,uint32_t obj,uint8_t *out,
                 size_t cap,uint32_t *written,uint32_t *gl_error);
} armr_gl_info_api_v1;
const armr_gl_info_api_v1 *armr_gl_get_info_api_v1(void);
#ifdef __cplusplus
}
#endif
#endif
