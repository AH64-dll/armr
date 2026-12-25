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
    case 12: glDepthRangef(f32bits(a[0]),f32bits(a[1])); break;
    case 13: glStencilMask(a[0]); break;
    case 14: glStencilFunc(a[0],i32bits(a[1]),a[2]); break;
    case 15: glStencilOp(a[0],a[1],a[2]); break;
    case 16: glStencilFuncSeparate(a[0],a[1],i32bits(a[2]),a[3]); break;
    case 17: glStencilOpSeparate(a[0],a[1],a[2],a[3]); break;
    case 18: glStencilMaskSeparate(a[0],a[1]); break;
    case 19: glBlendColor(f32bits(a[0]),f32bits(a[1]),f32bits(a[2]),f32bits(a[3])); break;
    case 20: glBlendFunc(a[0],a[1]); break;
    case 21: glBlendFuncSeparate(a[0],a[1],a[2],a[3]); break;
    case 22: glBlendEquation(a[0]); break;
    case 23: glBlendEquationSeparate(a[0],a[1]); break;
    case 24: glDepthFunc(a[0]); break;
    case 25: glCullFace(a[0]); break;
    case 26: glFrontFace(a[0]); break;
    case 27: glHint(a[0],a[1]); break;
    case 28: glLineWidth(f32bits(a[0])); break;
    case 29: glPolygonOffset(f32bits(a[0]),f32bits(a[1])); break;
    case 30: glSampleCoverage(f32bits(a[0]),(GLboolean)a[1]); break;
    case 31: glFlush(); break;
    case 32: glFinish(); break;
    case 0x1003:{GLint draw=-1;glGetIntegerv(GL_FRAMEBUFFER_BINDING,&draw);
        if(glGetError()!=GL_NO_ERROR||(GLuint)draw!=a[0])return ARMR_GFX_NOT_FRAMEBUFFER_ZERO;
        const char *ver=(const char*)glGetString(GL_VERSION),*ext=(const char*)glGetString(GL_EXTENSIONS);
        if(!ver||!ext)return ARMR_GFX_GL_ERROR;
        if(strncmp(ver,"OpenGL ES 3.",12)==0||strstr(ext,"GL_ANGLE_framebuffer_blit")||strstr(ext,"GL_NV_framebuffer_blit")){
            GLint read=-1;glGetIntegerv(0x8caa,&read);
            if(glGetError()!=GL_NO_ERROR||(GLuint)read!=a[0])return ARMR_GFX_NOT_FRAMEBUFFER_ZERO;
        }
        glBindFramebuffer(GL_FRAMEBUFFER,a[1]);break;
    }
    default:return ARMR_GFX_BAD_ARGUMENT;
    }
    *err=glGetError();return ARMR_GFX_OK;
}
const armr_gl_scalar_api_v1 *armr_gl_get_scalar_api_v1(void){
    static const armr_gl_scalar_api_v1 api={1,sizeof(armr_gl_scalar_api_v1),execute};
    return &api;
}
