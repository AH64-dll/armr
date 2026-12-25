#ifndef ARMR_GLES_SCALAR_H
#define ARMR_GLES_SCALAR_H
#include "armr_angle.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct armr_gl_scalar_v1 { uint32_t opcode; uint32_t a[4]; } armr_gl_scalar_v1;
typedef struct armr_gl_scalar_api_v1 {
    uint32_t abi_version,struct_size;
    int32_t (*execute)(const armr_angle_view_v1 *view,const armr_gl_scalar_v1 *call,uint32_t *gl_error);
} armr_gl_scalar_api_v1;
const armr_gl_scalar_api_v1 *armr_gl_get_scalar_api_v1(void);
#ifdef __cplusplus
}
#endif
#endif
