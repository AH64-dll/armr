// SPDX-License-Identifier: MIT
#include "armr_angle.h"
#include <EGL/egl.h>
#include <GLES2/gl2.h>
#include <string.h>
#define ARMR_MAX_READBACK (64u*1024u*1024u)
uint32_t armr_angle_abi_version(void) { return ARMR_ANGLE_ABI; }

int32_t armr_angle_capture_current(armr_angle_view_v1 *v) {
    if (!v) return ARMR_GFX_BAD_ARGUMENT;
    EGLDisplay d=eglGetCurrentDisplay();
    EGLContext c=eglGetCurrentContext();
    EGLSurface s=eglGetCurrentSurface(EGL_DRAW);
    if (d==EGL_NO_DISPLAY || c==EGL_NO_CONTEXT || s==EGL_NO_SURFACE ||
        s!=eglGetCurrentSurface(EGL_READ) || eglQueryAPI()!=EGL_OPENGL_ES_API)
        return ARMR_GFX_NOT_CURRENT;
    v->display=(uintptr_t)d; v->context=(uintptr_t)c; v->surface=(uintptr_t)s;
    return ARMR_GFX_OK;
}
static int32_t check(const armr_angle_view_v1 *v) {
    armr_angle_view_v1 now;
    if(!v) return ARMR_GFX_BAD_ARGUMENT;
    int32_t r=armr_angle_capture_current(&now);
    if(r!=ARMR_GFX_OK) return r;
    return (now.context==v->context && now.display==v->display && now.surface==v->surface)
            ? ARMR_GFX_OK : ARMR_GFX_NOT_CURRENT;
}
int32_t armr_angle_extent(const armr_angle_view_v1 *v, armr_angle_extent_v1 *ext) {
    if (!ext) return ARMR_GFX_BAD_ARGUMENT;
    int32_t r=check(v); if(r!=ARMR_GFX_OK) return r;
    EGLint w=0,h=0; EGLDisplay d=(EGLDisplay)v->display; EGLSurface s=(EGLSurface)v->surface;
    if(eglQuerySurface(d,s,EGL_WIDTH,&w)!=EGL_TRUE || eglQuerySurface(d,s,EGL_HEIGHT,&h)!=EGL_TRUE)
        return ARMR_GFX_EGL_ERROR;
    if(w<=0 || h<=0) return ARMR_GFX_BOUND;
    ext->width=(uint32_t)w; ext->height=(uint32_t)h; return ARMR_GFX_OK;
}
static int has_ext(const char *s, const char *name) {
    size_t n=strlen(name); const char *p=s;
    while((p=strstr(p,name))!=NULL){
        if((p==s || p[-1]==' ') && (p[n]=='\0' || p[n]==' ')) return 1;
        p+=n;
    }
    return 0;
}
static int is_zero(GLenum key) {
    GLint val=-1; glGetIntegerv(key,&val); return val==0 && glGetError()==GL_NO_ERROR;
}
static int32_t layout_for(uint32_t expected,armr_angle_extent_v1 ext,const uint32_t rect[4],uint32_t *alignment){
    if(!rect||!alignment)return ARMR_GFX_BAD_ARGUMENT;
    uint32_t x=rect[0],y=rect[1],w=rect[2],h=rect[3];
    if(x>ext.width||y>ext.height||w>ext.width-x||h>ext.height-y||
       (w&&h>ARMR_MAX_READBACK/(4ull*w)))return ARMR_GFX_BOUND;
    // Refuse rather than clear existing errors or overwrite guest pack state.
    if(glGetError()!=GL_NO_ERROR) return ARMR_GFX_GL_ERROR;
    // EGL_CONTEXT_CLIENT_VERSION can be 2 for a driver actually exposing ES3.
    // Base the ES3 pack/PBO checks on the effective GL context, not the request.
    const char *ver=(const char *)glGetString(GL_VERSION);
    const char *tag="OpenGL ES ";
    if(!ver || strncmp(ver,tag,10)!=0 || (ver[10]!='2' && ver[10]!='3') || ver[11]!='.')
        return ARMR_GFX_GL_ERROR;
    int maj=ver[10]-'0';
    const char *ex=(const char *)glGetString(GL_EXTENSIONS);
    if(!ex) return ARMR_GFX_GL_ERROR;
    GLenum binding=maj>=3 || has_ext(ex,"GL_ANGLE_framebuffer_blit") || has_ext(ex,"GL_NV_framebuffer_blit")
                    ? 0x8caa /* READ_FRAMEBUFFER_BINDING */ : GL_FRAMEBUFFER_BINDING;
    GLint active=0;glGetIntegerv(binding,&active);
    if(glGetError()!=GL_NO_ERROR||(GLuint)active!=expected)return ARMR_GFX_NOT_FRAMEBUFFER_ZERO;
    if(binding!=GL_FRAMEBUFFER_BINDING){
        glGetIntegerv(GL_FRAMEBUFFER_BINDING,&active);
        if(glGetError()!=GL_NO_ERROR||(GLuint)active!=expected)return ARMR_GFX_NOT_FRAMEBUFFER_ZERO;
    }
    /* A multisample default pbuffer is real, but this readback ABI cannot
       verify a portable color resolve. The tested Mesa driver rejects direct
       reads and returns black from a nominally successful blit. Do not
       silently downgrade the requested EGLConfig or present false pixels. */
    GLint samples=0; glGetIntegerv(GL_SAMPLE_BUFFERS,&samples);
    if(glGetError()!=GL_NO_ERROR)return ARMR_GFX_GL_ERROR;
    if(samples>0)return ARMR_GFX_MULTISAMPLE_READBACK;
    GLint align=0; glGetIntegerv(GL_PACK_ALIGNMENT,&align);
    if(glGetError()!=GL_NO_ERROR || !(align==1||align==2||align==4||align==8))
        return ARMR_GFX_PACK_STATE;
    if(maj>=3 || has_ext(ex,"GL_NV_pack_subimage")){
        if(!is_zero(0x0d02) || !is_zero(0x0d03) || !is_zero(0x0d04)) return ARMR_GFX_PACK_STATE;
    }
    if(maj>=3 || has_ext(ex,"GL_NV_pixel_buffer_object") || has_ext(ex,"GL_EXT_pixel_buffer_object")){
        if(!is_zero(0x88ed)) return ARMR_GFX_PACK_STATE;
    }
    if(has_ext(ex,"GL_ANGLE_pack_reverse_row_order") && !is_zero(0x93a4)) return ARMR_GFX_PACK_STATE;
    if(has_ext(ex,"GL_MESA_pack_invert") && !is_zero(0x8758)) return ARMR_GFX_PACK_STATE;
    *alignment=(uint32_t)align;return ARMR_GFX_OK;
}
static int32_t layout(const armr_angle_view_v1 *v,const uint32_t rect[4],uint32_t *alignment){
    armr_angle_extent_v1 ext;int32_t r=armr_angle_extent(v,&ext);return r==ARMR_GFX_OK?layout_for(0,ext,rect,alignment):r;
}
static int32_t copy_for(uint32_t fbo,armr_angle_extent_v1 ext,const uint32_t rect[4],uint8_t *dst,size_t len){
    uint32_t align=0;int32_t r=layout_for(fbo,ext,rect,&align);if(r!=ARMR_GFX_OK)return r;
    size_t expected=(size_t)rect[2]*rect[3]*4;
    if(len!=expected||(!dst&&len))return ARMR_GFX_BOUND;
    if(!len)return ARMR_GFX_OK;
    /* Host output is tight. If guest alignment would introduce row gaps, use
       one temporary scalar state change, then restore it even on driver errors. */
    int override=(rect[3]>1&&(rect[2]*4ull)%align!=0);
    if(override){glPixelStorei(GL_PACK_ALIGNMENT,1);if(glGetError()!=GL_NO_ERROR)return ARMR_GFX_PACK_STATE;}
    glReadPixels((GLint)rect[0],(GLint)rect[1],(GLsizei)rect[2],(GLsizei)rect[3],GL_RGBA,GL_UNSIGNED_BYTE,dst);
    int32_t result=glGetError()==GL_NO_ERROR?ARMR_GFX_OK:ARMR_GFX_GL_ERROR;
    if(override){glPixelStorei(GL_PACK_ALIGNMENT,(GLint)align);if(glGetError()!=GL_NO_ERROR)return ARMR_GFX_PACK_STATE;}
    return result;
}
static int32_t copy(const armr_angle_view_v1 *v,const uint32_t rect[4],uint8_t *dst,size_t len){
    armr_angle_extent_v1 ext;int32_t r=armr_angle_extent(v,&ext);return r==ARMR_GFX_OK?copy_for(0,ext,rect,dst,len):r;
}
const armr_pixel_api_v1 *armr_gl_get_pixel_api_v1(void){static const armr_pixel_api_v1 api={1,sizeof(armr_pixel_api_v1),layout,copy};return &api;}
static int32_t target_extent(const armr_angle_view_v1 *v,const uint32_t *q,armr_angle_extent_v1 *out){
    if(!q||!out)return ARMR_GFX_BAD_ARGUMENT;
    if(!q[4])return armr_angle_extent(v,out);
    int32_t r=check(v);if(r!=ARMR_GFX_OK)return r;
    GLint active=0;glGetIntegerv(GL_FRAMEBUFFER_BINDING,&active);
    if(glGetError()!=GL_NO_ERROR||(GLuint)active!=q[4])return ARMR_GFX_NOT_FRAMEBUFFER_ZERO;
    GLenum state=glCheckFramebufferStatus(GL_FRAMEBUFFER);
    if(glGetError()!=GL_NO_ERROR)return ARMR_GFX_GL_ERROR;
    if(state!=GL_FRAMEBUFFER_COMPLETE)return ARMR_GFX_INCOMPLETE_FBO;
    if(!q[5]||!q[6]||q[5]>2048||q[6]>2048)return ARMR_GFX_BOUND;
    out->width=q[5];out->height=q[6];return ARMR_GFX_OK;
}
static int32_t layout2(const armr_angle_view_v1 *v,const uint32_t *q,uint32_t *alignment){
    armr_angle_extent_v1 ext;int32_t r=target_extent(v,q,&ext);
    return r==ARMR_GFX_OK?layout_for(q[4],ext,q,alignment):r;
}
static int32_t copy2(const armr_angle_view_v1 *v,const uint32_t *q,uint8_t *dst,size_t len){
    armr_angle_extent_v1 ext;int32_t r=target_extent(v,q,&ext);
    return r==ARMR_GFX_OK?copy_for(q[4],ext,q,dst,len):r;
}
const armr_pixel_api_v1 *armr_gl_get_pixel_api_v2(void){static const armr_pixel_api_v1 api={2,sizeof(armr_pixel_api_v1),layout2,copy2};return &api;}
int32_t armr_angle_read_rgba8(const armr_angle_view_v1 *v,uint8_t *dst,size_t len){
    armr_angle_extent_v1 ext;int32_t r=armr_angle_extent(v,&ext);if(r!=ARMR_GFX_OK)return r;
    const uint32_t rect[4]={0,0,ext.width,ext.height};return copy_for(0,ext,rect,dst,len);
}
int32_t armr_angle_swap(const armr_angle_view_v1 *v) {
    int32_t r=check(v); if(r!=ARMR_GFX_OK) return r;
    return eglSwapBuffers((EGLDisplay)v->display,(EGLSurface)v->surface)==EGL_TRUE
        ? ARMR_GFX_OK : ARMR_GFX_EGL_ERROR;
}
const armr_angle_api_v1 *armr_angle_get_api_v1(void){
    static const armr_angle_api_v1 api={ARMR_ANGLE_ABI,sizeof(armr_angle_api_v1),
        armr_angle_capture_current,armr_angle_extent,armr_angle_read_rgba8,armr_angle_swap};
    return &api;
}
