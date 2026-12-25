// SPDX-License-Identifier: MIT
#include "armr_gles_draw.h"
#include <GLES2/gl2.h>
#include <EGL/egl.h>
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
static int valid_unpack(uint32_t w,uint32_t h,uint32_t align,uint32_t bpp,size_t len){
    const char *version=(const char *)glGetString(GL_VERSION), *ext=(const char *)glGetString(GL_EXTENSIONS);
    if(!version||!ext||strncmp(version,"OpenGL ES ",10)!=0||(version[10]!='2'&&version[10]!='3')||version[11]!='.'||
       !(align==1||align==2||align==4||align==8)||w>2048||h>2048)return 0;
    int es3=version[10]=='3';
    if(!eq(GL_UNPACK_ALIGNMENT,(GLint)align))return 0;
    if((es3||has_ext(ext,"GL_EXT_unpack_subimage"))&&(!eq(0x0cf2,0)||!eq(0x0cf3,0)||!eq(0x0cf4,0)))return 0;
    if((es3||has_ext(ext,"GL_NV_pixel_buffer_object")||has_ext(ext,"GL_EXT_pixel_buffer_object"))&&!eq(0x88ef,0))return 0;
    size_t row=(size_t)w*bpp,stride=(row+align-1)&~(size_t)(align-1);return len==(h?(h-1)*stride+row:0);
}
static GLfloat float32(uint32_t bits){GLfloat v;_Static_assert(sizeof(v)==4,"GLES float32");memcpy(&v,&bits,4);return v;}
static uint32_t le32(const uint8_t *p){return(uint32_t)p[0]|((uint32_t)p[1]<<8)|((uint32_t)p[2]<<16)|((uint32_t)p[3]<<24);}
/* Use aligned typed storage, not casts on an unaligned guest byte slice. */
static int uniform_vector(uint32_t op,const uint32_t a[6],const uint8_t *p,size_t n){
    static const unsigned widths[]={1,2,3,4,1,2,3,4,4,9,16};
    if(op<35||op>45)return 0;
    size_t width=widths[op-35];if(n>16384||a[1]>4096||n!=(size_t)a[1]*width*4u)return 0;
    GLint location;memcpy(&location,&a[0],4);GLsizei count=(GLsizei)a[1];
    if(op>=39&&op<=42){
        GLint v[4096];_Static_assert(sizeof(GLint)==4,"GLES int32");
        for(size_t i=0;i<n/4;i++){uint32_t bits=le32(p+4*i);memcpy(&v[i],&bits,4);}
        switch(op){case 39:glUniform1iv(location,count,v);break;case 40:glUniform2iv(location,count,v);break;case 41:glUniform3iv(location,count,v);break;case 42:glUniform4iv(location,count,v);break;}
    }else{
        GLfloat v[4096];for(size_t i=0;i<n/4;i++)v[i]=float32(le32(p+4*i));
        switch(op){case 35:glUniform1fv(location,count,v);break;case 36:glUniform2fv(location,count,v);break;case 37:glUniform3fv(location,count,v);break;case 38:glUniform4fv(location,count,v);break;
        case 43:glUniformMatrix2fv(location,count,GL_FALSE,v);break;case 44:glUniformMatrix3fv(location,count,GL_FALSE,v);break;case 45:glUniformMatrix4fv(location,count,GL_FALSE,v);break;}
    }return 1;
}
/* Host proc addresses remain private; the guest sees only registered virtual
   names/immutable guest import thunks. Query either actual ES3 or OES support. */
typedef void (GL_APIENTRYP gen_array)(GLsizei,GLuint*);
typedef void (GL_APIENTRYP bind_array)(GLuint);
typedef void (GL_APIENTRYP delete_array)(GLsizei,const GLuint*);
typedef GLboolean (GL_APIENTRYP is_array)(GLuint);
struct vao_api{gen_array gen;bind_array bind;delete_array drop;is_array exists;};
static int vao_functions(struct vao_api *a){
 const char *v=(const char*)glGetString(GL_VERSION),*ex=(const char*)glGetString(GL_EXTENSIONS);
 if(!v||!ex)return 0;
 int core=strncmp(v,"OpenGL ES 3.",12)==0;
 if(!core&&!has_ext(ex,"GL_OES_vertex_array_object"))return 0;
 a->gen=(gen_array)eglGetProcAddress(core?"glGenVertexArrays":"glGenVertexArraysOES");
 a->bind=(bind_array)eglGetProcAddress(core?"glBindVertexArray":"glBindVertexArrayOES");
 a->drop=(delete_array)eglGetProcAddress(core?"glDeleteVertexArrays":"glDeleteVertexArraysOES");
 a->exists=(is_array)eglGetProcAddress(core?"glIsVertexArray":"glIsVertexArrayOES");
 return a->gen&&a->bind&&a->drop&&a->exists;
}
int armr_gl_vao_supported(void){struct vao_api a;return vao_functions(&a);}
typedef void (GL_APIENTRYP divisor_fn)(GLuint,GLuint);
typedef void (GL_APIENTRYP arrays_inst_fn)(GLenum,GLint,GLsizei,GLsizei);
typedef void (GL_APIENTRYP elements_inst_fn)(GLenum,GLsizei,GLenum,const void*,GLsizei);
struct inst_api{divisor_fn divisor;arrays_inst_fn arrays;elements_inst_fn elements;};
static int inst_functions(struct inst_api *a){
 const char *v=(const char*)glGetString(GL_VERSION),*ex=(const char*)glGetString(GL_EXTENSIONS);
 if(!v||!ex)return 0;
 int core=strncmp(v,"OpenGL ES 3.",12)==0;
 if(!core&&!has_ext(ex,"GL_ANGLE_instanced_arrays"))return 0;
 a->divisor=(divisor_fn)eglGetProcAddress(core?"glVertexAttribDivisor":"glVertexAttribDivisorANGLE");
 a->arrays=(arrays_inst_fn)eglGetProcAddress(core?"glDrawArraysInstanced":"glDrawArraysInstancedANGLE");
 a->elements=(elements_inst_fn)eglGetProcAddress(core?"glDrawElementsInstanced":"glDrawElementsInstancedANGLE");
 return a->divisor&&a->arrays&&a->elements;
}
int armr_gl_instanced_supported(void){struct inst_api a;return inst_functions(&a);}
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
    case 0x1000: glBindBuffer(GL_ELEMENT_ARRAY_BUFFER,a[0]);break;
    case 13: glBufferData(GL_ARRAY_BUFFER,(GLsizeiptr)n,bytes,a[0]);break;
    case 0x1001: glBufferData(GL_ELEMENT_ARRAY_BUFFER,(GLsizeiptr)n,bytes,a[0]);break;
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
    case 0x1002: glPixelStorei(GL_PACK_ALIGNMENT,(GLint)a[1]);break;
    case 26: glPixelStorei(GL_UNPACK_ALIGNMENT,(GLint)a[1]);break;
    case 27: case 28:
        if(!valid_unpack(a[2],a[3],a[4],4,n))return ARMR_GFX_PACK_STATE;
        if(op==27)glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,(GLsizei)a[2],(GLsizei)a[3],0,GL_RGBA,GL_UNSIGNED_BYTE,bytes);
        else {glTexSubImage2D(GL_TEXTURE_2D,0,(GLint)a[0],(GLint)a[1],(GLsizei)a[2],(GLsizei)a[3],GL_RGBA,GL_UNSIGNED_BYTE,bytes);}break;
    case 29: glDeleteTextures(1,&a[0]);break;
    case 30: case 32:
        if(!n||bytes[n-1]!=0)return ARMR_GFX_BAD_ARGUMENT;
        *value=(uint32_t)(op==30?glGetUniformLocation(a[0],(const GLchar *)bytes):glGetAttribLocation(a[0],(const GLchar *)bytes));break;
    case 31: glUniform1i((GLint)a[0],(GLint)a[1]);break;
    case 33: glBufferSubData(a[0],(GLintptr)a[1],(GLsizeiptr)n,bytes);break;
    case 34: /* Never permit a host client-index pointer. */
        glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING,&i);*err=glGetError();if(*err)return ARMR_GFX_OK;
        if(i==0){*err=GL_INVALID_OPERATION;return ARMR_GFX_OK;}
        glDrawElements(a[0],(GLsizei)a[1],a[2],(const void *)(uintptr_t)a[3]);break;
    case 35:case 36:case 37:case 38:case 39:case 40:case 41:case 42:case 43:case 44:case 45:
        if(!uniform_vector(op,a,bytes,n))return ARMR_GFX_BAD_ARGUMENT;
        break;
    case 46:glUniform2i((GLint)a[0],(GLint)a[1],(GLint)a[2]);break;
    case 47:glUniform3i((GLint)a[0],(GLint)a[1],(GLint)a[2],(GLint)a[3]);break;
    case 48:glUniform4i((GLint)a[0],(GLint)a[1],(GLint)a[2],(GLint)a[3],(GLint)a[4]);break;
    case 49:glUniform1f((GLint)a[0],float32(a[1]));break;
    case 50:glUniform2f((GLint)a[0],float32(a[1]),float32(a[2]));break;
    case 51:glUniform3f((GLint)a[0],float32(a[1]),float32(a[2]),float32(a[3]));break;
    case 52:glUniform4f((GLint)a[0],float32(a[1]),float32(a[2]),float32(a[3]),float32(a[4]));break;
    case 53:{GLuint h=0;glGenFramebuffers(1,&h);*value=h;break;}
    case 54:glBindFramebuffer(GL_FRAMEBUFFER,a[0]);break;
    case 55:glFramebufferTexture2D(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_TEXTURE_2D,a[0],0);break;
    case 56:*value=glCheckFramebufferStatus(GL_FRAMEBUFFER);break;
    case 57:glDeleteFramebuffers(1,&a[0]);break;
    case 58:*value=glIsFramebuffer(a[0])?1u:0u;break;
    case 59:{GLuint h=0;glGenRenderbuffers(1,&h);*value=h;break;}
    case 60:glBindRenderbuffer(GL_RENDERBUFFER,a[0]);break;
    case 61:glRenderbufferStorage(GL_RENDERBUFFER,a[0],(GLsizei)a[1],(GLsizei)a[2]);break;
    case 62:glFramebufferRenderbuffer(GL_FRAMEBUFFER,a[0],GL_RENDERBUFFER,a[1]);break;
    case 63:glDeleteRenderbuffers(1,&a[0]);break;
    case 64:*value=glIsRenderbuffer(a[0])?1u:0u;break;
    case 65:glGetRenderbufferParameteriv(GL_RENDERBUFFER,a[0],&i);*value=(uint32_t)i;break;
    case 66:glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER,a[0],a[1],&i);*value=(uint32_t)i;break;
    case 0x1004:case 0x1005:{
        uint32_t align=a[4]&255u,level=a[4]>>8,fmt=a[5]&65535u,ty=a[5]>>16,bpp=0;
        if(ty==GL_UNSIGNED_BYTE){switch(fmt){case GL_ALPHA:case GL_LUMINANCE:bpp=1;break;case GL_LUMINANCE_ALPHA:bpp=2;break;case GL_RGB:bpp=3;break;case GL_RGBA:bpp=4;break;}}
        if((fmt==GL_RGB&&ty==GL_UNSIGNED_SHORT_5_6_5)||(fmt==GL_RGBA&&(ty==GL_UNSIGNED_SHORT_4_4_4_4||ty==GL_UNSIGNED_SHORT_5_5_5_1)))bpp=2;
        if(!bpp||level>11||a[2]>(2048u>>level)||a[3]>(2048u>>level)||!valid_unpack(a[2],a[3],align,bpp,n))return ARMR_GFX_PACK_STATE;
        /* Explicit packed shorts are little-endian on the supported x64 hosts.
           Storage is copied, resource-bounded and guest-independent. */
        if(op==0x1004)glTexImage2D(GL_TEXTURE_2D,(GLint)level,(GLint)fmt,(GLsizei)a[2],(GLsizei)a[3],0,fmt,ty,bytes);
        else glTexSubImage2D(GL_TEXTURE_2D,(GLint)level,(GLint)a[0],(GLint)a[1],(GLsizei)a[2],(GLsizei)a[3],fmt,ty,bytes);
        break;
    }
    case 67:glGenerateMipmap(GL_TEXTURE_2D);break;
    case 68:*value=glIsTexture(a[0])?1u:0u;break;
    case 69:case 70:glTexParameterf(GL_TEXTURE_2D,a[1],float32(a[2]));break;
    case 71:glTexParameteri(GL_TEXTURE_2D,a[1],(GLint)a[2]);break;
    case 72:{GLfloat f=0;glGetTexParameterfv(GL_TEXTURE_2D,a[1],&f);memcpy(value,&f,4);break;}
    case 73:glGetTexParameteriv(GL_TEXTURE_2D,a[1],&i);*value=(uint32_t)i;break;
    case 74:*value=glIsBuffer(a[0])?1u:0u;break;
    case 75:*value=glIsShader(a[0])?1u:0u;break;
    case 76:*value=glIsProgram(a[0])?1u:0u;break;
    case 77:*value=glIsEnabled(a[0])?1u:0u;break;
    case 78:glValidateProgram(a[0]);break;
    case 79:glReleaseShaderCompiler();break;
    case 80:glGetBufferParameteriv(a[0],a[1],&i);*value=(uint32_t)i;break;
    case 81:case 85:glVertexAttrib1f(a[0],float32(a[1]));break;
    case 82:case 86:glVertexAttrib2f(a[0],float32(a[1]),float32(a[2]));break;
    case 83:case 87:glVertexAttrib3f(a[0],float32(a[1]),float32(a[2]),float32(a[3]));break;
    case 84:case 88:glVertexAttrib4f(a[0],float32(a[1]),float32(a[2]),float32(a[3]),float32(a[4]));break;
    case 90:case 91:{
        GLint samples=0;glGetIntegerv(GL_SAMPLE_BUFFERS,&samples);*err=glGetError();if(*err)return ARMR_GFX_OK;
        if(samples){*err=GL_INVALID_OPERATION;return ARMR_GFX_OK;}
        if(op==90){
            if(n||a[0]>11||a[4]>(2048u>>a[0])||a[5]>(2048u>>a[0]))return ARMR_GFX_BAD_ARGUMENT;
            glCopyTexImage2D(GL_TEXTURE_2D,(GLint)a[0],a[1],(GLint)a[2],(GLint)a[3],(GLsizei)a[4],(GLsizei)a[5],0);
        }else{
            if(n!=4||a[0]>11||a[5]>(2048u>>a[0])||le32(bytes)>(2048u>>a[0]))return ARMR_GFX_BAD_ARGUMENT;
            glCopyTexSubImage2D(GL_TEXTURE_2D,(GLint)a[0],(GLint)a[1],(GLint)a[2],(GLint)a[3],(GLint)a[4],(GLsizei)a[5],(GLsizei)le32(bytes));
        }break;
    }
    case 92:{
        const char *ext=(const char*)glGetString(GL_EXTENSIONS),*version=(const char*)glGetString(GL_VERSION);
        if(!ext||!version||!has_ext(ext,"GL_OES_compressed_ETC1_RGB8_texture")){*err=GL_INVALID_ENUM;return ARMR_GFX_OK;}
        if(a[0]>11||a[1]>(2048u>>a[0])||a[2]>(2048u>>a[0])||a[3]!=0x8d64||
           n!=((a[1]+3u)/4u)*((a[2]+3u)/4u)*8u)return ARMR_GFX_BAD_ARGUMENT;
        int es3=strncmp(version,"OpenGL ES 3.",12)==0;
        if((es3||has_ext(ext,"GL_NV_pixel_buffer_object")||has_ext(ext,"GL_EXT_pixel_buffer_object"))&&!eq(0x88ef,0))return ARMR_GFX_PACK_STATE;
        glCompressedTexImage2D(GL_TEXTURE_2D,(GLint)a[0],a[3],(GLsizei)a[1],(GLsizei)a[2],0,(GLsizei)n,bytes);break;
    }
    case 94:case 95:case 96:case 97:{
        struct vao_api vao;
        if(!vao_functions(&vao)){*err=GL_INVALID_OPERATION;return ARMR_GFX_OK;}
        if(op==94){GLuint h=0;vao.gen(1,&h);*value=h;}
        else if(op==95)vao.bind(a[0]);
        else if(op==96)vao.drop(1,&a[0]);
        else *value=vao.exists(a[0])?1u:0u;
        break;
    }
    case 106:case 107:case 108:{
        struct inst_api ainst;
        if(!inst_functions(&ainst)){*err=GL_INVALID_OPERATION;return ARMR_GFX_OK;}
        if(op==106){ainst.divisor(a[0],a[1]);}
        else if(op==107)ainst.arrays(a[0],(GLint)a[1],(GLsizei)a[2],(GLsizei)a[3]);
        else{
            glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING,&i);
            *err=glGetError();if(*err)return ARMR_GFX_OK;
            if(!i){*err=GL_INVALID_OPERATION;return ARMR_GFX_OK;}
            ainst.elements(a[0],(GLsizei)a[1],a[2],(const void*)(uintptr_t)a[3],(GLsizei)a[4]);
        }break;
    }
    default:return ARMR_GFX_BAD_ARGUMENT;
    }
    *err=glGetError();return ARMR_GFX_OK;
}
const armr_gl_draw_api_v1 *armr_gl_get_draw_api_v1(void){
    static const armr_gl_draw_api_v1 api={1,sizeof(armr_gl_draw_api_v1),execute};return &api;
}
