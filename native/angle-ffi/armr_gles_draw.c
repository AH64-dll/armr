// SPDX-License-Identifier: MIT
#include "armr_gles_draw.h"
#include <GLES2/gl2.h>
#include <limits.h>
#include <string.h>

/* A checked guest payload must not become a native PBO offset and GL row/skip
   state must not consume beyond it. Check extension presence on actual ES2/3. */
static int has_ext(const char *list,const char *name){
    size_t n=strlen(name);const char *p=list;while((p=strstr(p,name))!=NULL){
        if((p==list||p[-1]==' ')&&(p[n]==0||p[n]==' '))return 1;
        p+=n;
    }return 0;
}
static int eq(GLenum key,GLint expected){GLint v=-1;glGetIntegerv(key,&v);return glGetError()==GL_NO_ERROR&&v==expected;}
static int valid_unpack(uint32_t w,uint32_t h,uint32_t align,size_t len){
    const char *version=(const char *)glGetString(GL_VERSION), *ext=(const char *)glGetString(GL_EXTENSIONS);
    if(!version||!ext||strncmp(version,"OpenGL ES ",10)!=0||(version[10]!='2'&&version[10]!='3')||version[11]!='.'||
       !(align==1||align==2||align==4||align==8)||w>2048||h>2048)return 0;
    int es3=version[10]=='3';
    if(!eq(GL_UNPACK_ALIGNMENT,(GLint)align))return 0;
    if((es3||has_ext(ext,"GL_EXT_unpack_subimage"))&&(!eq(0x0cf2,0)||!eq(0x0cf3,0)||!eq(0x0cf4,0)))return 0;
    if((es3||has_ext(ext,"GL_NV_pixel_buffer_object")||has_ext(ext,"GL_EXT_pixel_buffer_object"))&&!eq(0x88ef,0))return 0;
    size_t row=(size_t)w*4,stride=(row+align-1)&~(size_t)(align-1);return len==(h?(h-1)*stride+row:0);
}
static int32_t execute(const armr_angle_view_v1 *v,uint32_t op,const uint32_t a[6],
                       const uint8_t *bytes,size_t n,uint32_t *value,uint32_t *err) {
    armr_angle_view_v1 actual; GLint i=0;
    if(!v||!a||!value||!err||n>(size_t)INT_MAX||(!bytes&&n))return ARMR_GFX_BAD_ARGUMENT;
    if(armr_angle_capture_current(&actual)!=ARMR_GFX_OK||v->display!=actual.display||
       v->context!=actual.context||v->surface!=actual.surface)return ARMR_GFX_NOT_CURRENT;
    *value=0; *err=GL_NO_ERROR;
    switch(op){
    case 1: *value=glCreateShader(a[0]);break;
    case 2:{const GLchar *src=(const GLchar *)bytes;GLint l=(GLint)n;
        if(!src)return ARMR_GFX_BAD_ARGUMENT;
        glShaderSource(a[0],1,&src,&l);break;}
    case 3: glCompileShader(a[0]);break;
    case 4: glGetShaderiv(a[0],a[1],&i);*value=(uint32_t)i;break;
    case 5: *value=glCreateProgram();break;
    case 6: glAttachShader(a[0],a[1]);break;
    case 7:
        if(!n||bytes[n-1]!=0)return ARMR_GFX_BAD_ARGUMENT;
        glBindAttribLocation(a[0],a[1],(const GLchar *)bytes);break;
    case 8: glLinkProgram(a[0]);break;
    case 9: glGetProgramiv(a[0],a[1],&i);*value=(uint32_t)i;break;
    case 10: glUseProgram(a[0]);break;
    case 11: {GLuint name=0;glGenBuffers(1,&name);*value=name;break;}
    case 12: glBindBuffer(GL_ARRAY_BUFFER,a[0]);break;
    case 13: glBufferData(GL_ARRAY_BUFFER,(GLsizeiptr)n,bytes,a[0]);break;
    case 14: glEnableVertexAttribArray(a[0]);break;
    case 15: glDisableVertexAttribArray(a[0]);break;
    case 16: /* Never expose an address in the calling process as a client array. */
        glGetIntegerv(GL_ARRAY_BUFFER_BINDING,&i);
        *err=glGetError();if(*err!=GL_NO_ERROR)return ARMR_GFX_OK;
        if(i==0){*err=GL_INVALID_OPERATION;return ARMR_GFX_OK;}
        glVertexAttribPointer(a[0],(GLint)a[1],a[2],(GLboolean)a[3],(GLsizei)a[4],(const void *)(uintptr_t)a[5]);break;
    case 17: glDrawArrays(a[0],(GLint)a[1],(GLsizei)a[2]);break;
    case 18: glDeleteBuffers(1,&a[0]);break;
    case 19: glDeleteShader(a[0]);break;
    case 20: glDeleteProgram(a[0]);break;
    case 21: glDetachShader(a[0],a[1]);break;
    case 22: {GLuint name=0;glGenTextures(1,&name);*value=name;break;}
    case 23: glActiveTexture(a[0]);break;
    case 24: glBindTexture(GL_TEXTURE_2D,a[0]);break;
    case 25: glTexParameteri(GL_TEXTURE_2D,a[1],(GLint)a[2]);break;
    case 26: glPixelStorei(GL_UNPACK_ALIGNMENT,(GLint)a[1]);break;
    case 27: case 28:
        if(!valid_unpack(a[2],a[3],a[4],n))return ARMR_GFX_PACK_STATE;
        if(op==27)glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,(GLsizei)a[2],(GLsizei)a[3],0,GL_RGBA,GL_UNSIGNED_BYTE,bytes);
        else {glTexSubImage2D(GL_TEXTURE_2D,0,(GLint)a[0],(GLint)a[1],(GLsizei)a[2],(GLsizei)a[3],GL_RGBA,GL_UNSIGNED_BYTE,bytes);}break;
    case 29: glDeleteTextures(1,&a[0]);break;
    case 30: case 32:
        if(!n||bytes[n-1]!=0)return ARMR_GFX_BAD_ARGUMENT;
        *value=(uint32_t)(op==30?glGetUniformLocation(a[0],(const GLchar *)bytes):glGetAttribLocation(a[0],(const GLchar *)bytes));break;
    case 31: glUniform1i((GLint)a[0],(GLint)a[1]);break;
    default:return ARMR_GFX_BAD_ARGUMENT;
    }
    *err=glGetError();return ARMR_GFX_OK;
}
const armr_gl_draw_api_v1 *armr_gl_get_draw_api_v1(void){
    static const armr_gl_draw_api_v1 api={1,sizeof(armr_gl_draw_api_v1),execute};return &api;
}
