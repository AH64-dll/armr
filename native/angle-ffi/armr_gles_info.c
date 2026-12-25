// SPDX-License-Identifier: MIT
#include "armr_gles_info.h"
#include <GLES2/gl2.h>
#include <string.h>
static unsigned components(GLenum p){
 switch(p){
 case GL_VIEWPORT:case GL_SCISSOR_BOX:case GL_COLOR_WRITEMASK:case GL_COLOR_CLEAR_VALUE: case GL_BLEND_COLOR:return 4;
 case GL_DEPTH_RANGE:case GL_MAX_VIEWPORT_DIMS:case GL_ALIASED_LINE_WIDTH_RANGE:case GL_ALIASED_POINT_SIZE_RANGE:return 2;
 case GL_DITHER:case GL_BLEND:case GL_CULL_FACE:case GL_DEPTH_TEST:case GL_STENCIL_TEST:case GL_SCISSOR_TEST:
 case GL_DEPTH_WRITEMASK:case GL_DEPTH_CLEAR_VALUE:case GL_DEPTH_FUNC:case GL_LINE_WIDTH: case GL_PACK_ALIGNMENT:
 case GL_UNPACK_ALIGNMENT:case GL_CURRENT_PROGRAM:case GL_ARRAY_BUFFER_BINDING:case GL_ELEMENT_ARRAY_BUFFER_BINDING:
 case GL_MAX_RENDERBUFFER_SIZE:case GL_RENDERBUFFER_BINDING:case GL_FRAMEBUFFER_BINDING:case GL_TEXTURE_BINDING_2D:case GL_ACTIVE_TEXTURE:case GL_MAX_VERTEX_ATTRIBS:case GL_MAX_TEXTURE_SIZE:
 case GL_MAX_TEXTURE_IMAGE_UNITS: case GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS:case GL_RED_BITS:case GL_GREEN_BITS:case GL_BLUE_BITS:
 case GL_ALPHA_BITS:case GL_DEPTH_BITS:case GL_STENCIL_BITS:return 1;
 default:return 0;
 }
}
static void emit(uint8_t *a,uint32_t v){a[0]=(uint8_t)v;a[1]=(uint8_t)(v>>8);a[2]=(uint8_t)(v>>16);a[3]=(uint8_t)(v>>24);}
static int32_t info(const armr_angle_view_v1 *v,uint32_t op,uint32_t key,uint32_t object,uint8_t *dst,
                    size_t cap,uint32_t *written,uint32_t *err){
 armr_angle_view_v1 current;
 if(!v||!written||!err||(!dst&&cap)||cap>65536)return ARMR_GFX_BAD_ARGUMENT;
 if(armr_angle_capture_current(&current)!=ARMR_GFX_OK||current.display!=v->display||current.context!=v->context||
    current.surface!=v->surface)return ARMR_GFX_NOT_CURRENT;
 *written=0;*err=GL_NO_ERROR;
 if(op>=1&&op<=3){
    unsigned n=components(key);size_t want=n*(op==3?1u:4u);
    if(!n){*err=GL_INVALID_ENUM;return ARMR_GFX_OK;}
    if(cap<want)return ARMR_GFX_BAD_ARGUMENT;
    _Static_assert(sizeof(GLint)==4&&sizeof(GLfloat)==4&&sizeof(GLboolean)==1,"ES scalar widths");
    if(op==1){GLint values[4]={0};glGetIntegerv(key,values);for(unsigned i=0;i<n;i++)emit(dst+4*i,(uint32_t)values[i]);}
    if(op==2){GLfloat values[4]={0};glGetFloatv(key,values);for(unsigned i=0;i<n;i++){uint32_t bits;memcpy(&bits,&values[i],4);emit(dst+4*i,bits);}}
    if(op==3){GLboolean values[4]={0};glGetBooleanv(key,values);memcpy(dst,values,n);}
    *err=glGetError();if(!*err)*written=(uint32_t)want;return ARMR_GFX_OK;
 }
 if(op==4||op==5){
    GLsizei length=0;GLchar discard=0;GLchar *out=cap?(GLchar*)dst:&discard;
    if(op==4)glGetShaderInfoLog(object,(GLsizei)cap,&length,out);
    else glGetProgramInfoLog(object,(GLsizei)cap,&length,out);
    *err=glGetError();if(*err)return ARMR_GFX_OK;
    if(length<0||(cap&&((size_t)length>=cap))||(!cap&&length))return ARMR_GFX_GL_ERROR;
    if(cap)dst[length]=0;
    *written=(uint32_t)length;return ARMR_GFX_OK;
 }
 if(op==6){
    if(key!=GL_VENDOR&&key!=GL_RENDERER){*err=GL_INVALID_ENUM;return ARMR_GFX_OK;}
    const GLubyte *v=glGetString(key);*err=glGetError();
    if(*err)return ARMR_GFX_OK;
    if(!v||!cap)return ARMR_GFX_GL_ERROR;
    size_t n=0;while(n<cap&&v[n])n++;
    if(n==0||n==cap)return ARMR_GFX_BOUND;
    memcpy(dst,v,n+1);*written=(uint32_t)(n+1);return ARMR_GFX_OK;
 }
 return ARMR_GFX_BAD_ARGUMENT;
}
const armr_gl_info_api_v1 *armr_gl_get_info_api_v1(void){static const armr_gl_info_api_v1 api={1,sizeof(armr_gl_info_api_v1),info};return &api;}
