// SPDX-License-Identifier: MIT
#include "armr_gles_info.h"
#include "armr_gles_draw.h"
#include <GLES2/gl2.h>
#include <string.h>
#include <stdio.h>
static int etc1_present(void){
 const char *name="GL_OES_compressed_ETC1_RGB8_texture",*list=(const char*)glGetString(GL_EXTENSIONS);
 if(!list)return -1;
 const char *start=list;size_t n=strlen(name);
 while((list=strstr(list,name))!=NULL){if((list==start||list[-1]==' ')&&(list[n]==0||list[n]==' '))return 1;list+=n;}
 return 0;
}
static unsigned components(GLenum p){
 switch(p){
 case GL_VIEWPORT:case GL_SCISSOR_BOX:case GL_COLOR_WRITEMASK:case GL_COLOR_CLEAR_VALUE: case GL_BLEND_COLOR:return 4;
 case GL_DEPTH_RANGE:case GL_MAX_VIEWPORT_DIMS:case GL_ALIASED_LINE_WIDTH_RANGE:case GL_ALIASED_POINT_SIZE_RANGE:return 2;
 case GL_DITHER:case GL_BLEND:case GL_CULL_FACE:case GL_DEPTH_TEST:case GL_STENCIL_TEST:case GL_SCISSOR_TEST:
 case GL_DEPTH_WRITEMASK:case GL_DEPTH_CLEAR_VALUE:case GL_DEPTH_FUNC:case GL_LINE_WIDTH: case GL_PACK_ALIGNMENT:
 case GL_UNPACK_ALIGNMENT:case GL_CURRENT_PROGRAM:case GL_ARRAY_BUFFER_BINDING:case GL_ELEMENT_ARRAY_BUFFER_BINDING:
 case 0x85b5:case GL_MAX_RENDERBUFFER_SIZE:case GL_RENDERBUFFER_BINDING:case GL_FRAMEBUFFER_BINDING:case GL_TEXTURE_BINDING_2D:case GL_ACTIVE_TEXTURE:case GL_MAX_VERTEX_ATTRIBS:case GL_MAX_TEXTURE_SIZE:
 case GL_MAX_TEXTURE_IMAGE_UNITS: case GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS:case GL_RED_BITS:case GL_GREEN_BITS:case GL_BLUE_BITS:
 case GL_ALPHA_BITS:case GL_DEPTH_BITS:case GL_STENCIL_BITS:
 case GL_BLEND_SRC_RGB:case GL_BLEND_DST_RGB:case GL_BLEND_SRC_ALPHA:case GL_BLEND_DST_ALPHA:
 case GL_BLEND_EQUATION_RGB:case GL_BLEND_EQUATION_ALPHA:case GL_CULL_FACE_MODE:case GL_FRONT_FACE:
 case GL_POLYGON_OFFSET_FACTOR:case GL_POLYGON_OFFSET_UNITS:case GL_POLYGON_OFFSET_FILL:
 case GL_STENCIL_CLEAR_VALUE:case GL_STENCIL_FUNC:case GL_STENCIL_REF:case GL_STENCIL_VALUE_MASK:
 case GL_STENCIL_WRITEMASK:case GL_STENCIL_FAIL:case GL_STENCIL_PASS_DEPTH_FAIL:case GL_STENCIL_PASS_DEPTH_PASS:
 case GL_STENCIL_BACK_FUNC:case GL_STENCIL_BACK_REF:case GL_STENCIL_BACK_VALUE_MASK:case GL_STENCIL_BACK_WRITEMASK:
 case GL_STENCIL_BACK_FAIL:case GL_STENCIL_BACK_PASS_DEPTH_FAIL:case GL_STENCIL_BACK_PASS_DEPTH_PASS:
 case GL_MAX_VERTEX_UNIFORM_VECTORS:case GL_MAX_FRAGMENT_UNIFORM_VECTORS:case GL_MAX_VARYING_VECTORS:case GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS:
 case GL_SAMPLES:case GL_SAMPLE_BUFFERS:case GL_SAMPLE_COVERAGE_VALUE:case GL_SAMPLE_COVERAGE_INVERT:
 case GL_SAMPLE_ALPHA_TO_COVERAGE:case GL_SAMPLE_COVERAGE:return 1;
 default:return 0;
 }
}
static void emit(uint8_t *a,uint32_t v){a[0]=(uint8_t)v;a[1]=(uint8_t)(v>>8);a[2]=(uint8_t)(v>>16);a[3]=(uint8_t)(v>>24);}
/* Resolve locations via real ES2 program reflection. The output of
   glGetUniform is one array element, never the entire declared array.
   No guessed consecutive locations or array stride. */
static unsigned uniform_components(GLenum type){
 switch(type){
 case GL_FLOAT:case GL_INT:case GL_BOOL:case GL_SAMPLER_2D:case GL_SAMPLER_CUBE:return 1;
 case GL_FLOAT_VEC2:case GL_INT_VEC2:case GL_BOOL_VEC2:return 2;
 case GL_FLOAT_VEC3:case GL_INT_VEC3:case GL_BOOL_VEC3:return 3;
 case GL_FLOAT_VEC4:case GL_INT_VEC4:case GL_BOOL_VEC4:case GL_FLOAT_MAT2:return 4;
 case GL_FLOAT_MAT3:return 9; case GL_FLOAT_MAT4:return 16;default:return 0;}
}
static unsigned width_of_uniform(GLuint program,GLint wanted,uint32_t *err){
 GLint active=0,max=0;
 if(wanted<0){*err=GL_INVALID_OPERATION;return 0;}
 glGetProgramiv(program,GL_ACTIVE_UNIFORMS,&active);*err=glGetError();if(*err)return 0;
 glGetProgramiv(program,GL_ACTIVE_UNIFORM_MAX_LENGTH,&max);*err=glGetError();if(*err)return 0;
 if(active<0||active>4096||max<0||max>257){*err=GL_INVALID_OPERATION;return 0;}
 unsigned inspected=0;
 for(GLint i=0;i<active;i++){
    GLchar name[257]={0};GLsizei len=0;GLint count=0;GLenum type=0;
    glGetActiveUniform(program,(GLuint)i,257,&len,&count,&type,name);*err=glGetError();if(*err)return 0;
    if(len<1||len>=257||name[len]||count<1||count>4096){*err=GL_INVALID_OPERATION;return 0;}
    char *array=strstr(name,"[0]");
    for(GLint j=0;j<count;j++){
        if(++inspected>4096){*err=GL_INVALID_OPERATION;return 0;}
        char field[272];const char *query=name;
        if(j>0){
            int n=array?snprintf(field,sizeof field,"%.*s[%d]%s",(int)(array-name),name,j,array+3)
                :snprintf(field,sizeof field,"%s[%d]",name,j);
            if(n<0||(size_t)n>=sizeof field){*err=GL_INVALID_OPERATION;return 0;}
            query=field;
        }
        GLint actual=glGetUniformLocation(program,query);*err=glGetError();if(*err)return 0;
        if(actual==wanted){unsigned w=uniform_components(type);if(!w)*err=GL_INVALID_OPERATION;return w;}
    }
 }
 *err=GL_INVALID_OPERATION;return 0;
}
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
 if(op==4||op==5||op==7){
    GLsizei length=0;GLchar discard=0;GLchar *out=cap?(GLchar*)dst:&discard;
    if(op==4)glGetShaderInfoLog(object,(GLsizei)cap,&length,out);
    else if(op==5)glGetProgramInfoLog(object,(GLsizei)cap,&length,out);
    else glGetShaderSource(object,(GLsizei)cap,&length,out);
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
 if(op==8){
    unsigned n;
    switch(key){
    case GL_CURRENT_VERTEX_ATTRIB:n=4;break;
    case GL_VERTEX_ATTRIB_ARRAY_ENABLED:case GL_VERTEX_ATTRIB_ARRAY_SIZE:case GL_VERTEX_ATTRIB_ARRAY_STRIDE:
    case GL_VERTEX_ATTRIB_ARRAY_TYPE:case GL_VERTEX_ATTRIB_ARRAY_NORMALIZED:case GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING:case 0x88fe:n=1;break;
    default:*err=GL_INVALID_ENUM;return ARMR_GFX_OK;
    }
    if(cap<n*4u||object>=8)return ARMR_GFX_BAD_ARGUMENT;
    GLfloat values[4]={0};glGetVertexAttribfv(object,key,values);*err=glGetError();if(*err)return ARMR_GFX_OK;
    for(unsigned i=0;i<n;i++){uint32_t v;memcpy(&v,&values[i],4);emit(dst+i*4,v);}
    *written=n*4u;return ARMR_GFX_OK;
 }
 if(op==9){
    if(cap!=12)return ARMR_GFX_BAD_ARGUMENT;
    GLint range[2]={0},precision=0;glGetShaderPrecisionFormat(key,object,range,&precision);*err=glGetError();if(*err)return ARMR_GFX_OK;
    emit(dst,(uint32_t)range[0]);emit(dst+4,(uint32_t)range[1]);emit(dst+8,(uint32_t)precision);*written=12;return ARMR_GFX_OK;
 }
 if(op==10||op==11){
    if(cap<12)return ARMR_GFX_BAD_ARGUMENT;
    GLsizei length=0;GLint size=0;GLenum type=0;GLchar scratch=0;
    GLsizei limit=(GLsizei)(cap-12);GLchar *name=limit?(GLchar*)(dst+12):&scratch;
    if(op==10)glGetActiveUniform(object,key,limit,&length,&size,&type,name);
    else glGetActiveAttrib(object,key,limit,&length,&size,&type,name);
    *err=glGetError();if(*err)return ARMR_GFX_OK;
    if(length<0||(limit&&length>=limit)||(!limit&&length)||size<=0)return ARMR_GFX_GL_ERROR;
    emit(dst,(uint32_t)length);emit(dst+4,(uint32_t)size);emit(dst+8,type);
    if(limit)dst[12+length]=0;
    *written=12u+(limit?(uint32_t)length+1u:0u);return ARMR_GFX_OK;
 }
 if(op==12){
    if(key>256||cap!=key*4u)return ARMR_GFX_BAD_ARGUMENT;
    GLsizei count=0;GLuint names[256]={0};
    glGetAttachedShaders(object,(GLsizei)key,&count,names);*err=glGetError();if(*err)return ARMR_GFX_OK;
    if(count<0||(uint32_t)count>key)return ARMR_GFX_GL_ERROR;
    for(GLsizei i=0;i<count;i++){emit(dst+4*i,names[i]);}
    *written=(uint32_t)count*4u;return ARMR_GFX_OK;
 }
 if(op==13||op==14){
    if(cap!=64)return ARMR_GFX_BAD_ARGUMENT;
    GLint location;memcpy(&location,&key,4);
    unsigned count=width_of_uniform(object,location,err);if(*err)return ARMR_GFX_OK;
    if(!count||count>16)return ARMR_GFX_GL_ERROR;
    if(op==13){GLfloat words[16]={0};glGetUniformfv(object,location,words);for(unsigned i=0;i<count;i++){uint32_t b;memcpy(&b,&words[i],4);emit(dst+4*i,b);}}
    else{GLint words[16]={0};glGetUniformiv(object,location,words);for(unsigned i=0;i<count;i++)emit(dst+4*i,(uint32_t)words[i]);}
    *err=glGetError();if(*err)return ARMR_GFX_OK;*written=count*4u;return ARMR_GFX_OK;
 }
 if(op==15){
    if(cap!=4)return ARMR_GFX_BAD_ARGUMENT;
    int enabled=etc1_present();*err=glGetError();
    if(*err)return ARMR_GFX_OK;
    if(enabled<0)return ARMR_GFX_GL_ERROR;
    emit(dst,(uint32_t)enabled);*written=4;return ARMR_GFX_OK;
 }
 if(op==16){
    if(cap!=4)return ARMR_GFX_BAD_ARGUMENT;
    int enabled=armr_gl_vao_supported();*err=glGetError();if(*err)return ARMR_GFX_OK;
    emit(dst,(uint32_t)(enabled!=0));*written=4;return ARMR_GFX_OK;
 }
 if(op==17){
    if(cap!=4)return ARMR_GFX_BAD_ARGUMENT;
    int enabled=armr_gl_instanced_supported();*err=glGetError();if(*err)return ARMR_GFX_OK;
    emit(dst,(uint32_t)(enabled!=0));*written=4;return ARMR_GFX_OK;
 }
 return ARMR_GFX_BAD_ARGUMENT;
}
const armr_gl_info_api_v1 *armr_gl_get_info_api_v1(void){static const armr_gl_info_api_v1 api={1,sizeof(armr_gl_info_api_v1),info};return &api;}
