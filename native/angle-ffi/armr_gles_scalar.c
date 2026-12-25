// SPDX-License-Identifier: MIT
#include "armr_gles_scalar.h"
#include <GLES2/gl2.h>
#include <string.h>
static GLfloat f32bits(uint32_t bits){
    GLfloat result;
    _Static_assert(sizeof(GLfloat)==sizeof(bits),"GLES float width");
    memcpy(&result,&bits,sizeof(bits));
    return result;
}
static GLint i32bits(uint32_t bits){
    GLint result;
    _Static_assert(sizeof(GLint)==sizeof(bits),"GLES integer width");
    memcpy(&result,&bits,sizeof(bits));
    return result;
}
static int32_t execute(const armr_angle_view_v1 *view,const armr_gl_scalar_v1 *call,uint32_t *err){
    if(!view || !call || !err)return ARMR_GFX_BAD_ARGUMENT;
    armr_angle_view_v1 current;
    if(armr_angle_capture_current(&current)!=ARMR_GFX_OK || current.display!=view->display ||
       current.surface!=view->surface || current.context!=view->context)return ARMR_GFX_NOT_CURRENT;
    const uint32_t *a=call->a;
    switch(call->opcode){
    case 1: glViewport(i32bits(a[0]),i32bits(a[1]),i32bits(a[2]),i32bits(a[3])); break;
    case 2: glEnable(a[0]); break;
    case 3: glDisable(a[0]); break;
    case 4: glScissor(i32bits(a[0]),i32bits(a[1]),i32bits(a[2]),i32bits(a[3])); break;
    case 5: glClearColor(f32bits(a[0]),f32bits(a[1]),f32bits(a[2]),f32bits(a[3]));break;
    case 6: glClear(a[0]);break;
    case 7: glClearDepthf(f32bits(a[0]));break;
    case 8: glDepthMask((GLboolean)a[0]);break;
    case 9: glColorMask((GLboolean)a[0],(GLboolean)a[1],(GLboolean)a[2],(GLboolean)a[3]);break;
    case 10: glClearStencil(i32bits(a[0]));break;
    default:return ARMR_GFX_BAD_ARGUMENT;
    }
    *err=glGetError();return ARMR_GFX_OK;
}
const armr_gl_scalar_api_v1 *armr_gl_get_scalar_api_v1(void){
    static const armr_gl_scalar_api_v1 api={1,sizeof(armr_gl_scalar_api_v1),execute};
    return &api;
}
