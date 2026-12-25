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
int32_t armr_angle_read_rgba8(const armr_angle_view_v1 *v, uint8_t *dst, size_t len) {
    if(!dst) return ARMR_GFX_BAD_ARGUMENT;
    armr_angle_extent_v1 ext;
    int32_t r=armr_angle_extent(v,&ext); if(r!=ARMR_GFX_OK) return r;
    if(ext.width>ARMR_MAX_READBACK/4u || ext.height>ARMR_MAX_READBACK/(4u*ext.width) ||
        len!=(size_t)ext.width*ext.height*4u) return ARMR_GFX_BOUND;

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
    if(!is_zero(maj>=3 || has_ext(ex,"GL_ANGLE_framebuffer_blit") || has_ext(ex,"GL_NV_framebuffer_blit")
                    ? 0x8caa /* READ_FRAMEBUFFER_BINDING */ : GL_FRAMEBUFFER_BINDING))
        return ARMR_GFX_NOT_FRAMEBUFFER_ZERO;
    GLint align=0; glGetIntegerv(GL_PACK_ALIGNMENT,&align);
    if(glGetError()!=GL_NO_ERROR || !(align==1||align==2||align==4||(align==8 && ext.width%2==0)))
        return ARMR_GFX_PACK_STATE;
    if(maj>=3 || has_ext(ex,"GL_NV_pack_subimage")){
        if(!is_zero(0x0d02) || !is_zero(0x0d03) || !is_zero(0x0d04)) return ARMR_GFX_PACK_STATE;
    }
    if(maj>=3 || has_ext(ex,"GL_NV_pixel_buffer_object") || has_ext(ex,"GL_EXT_pixel_buffer_object")){
        if(!is_zero(0x88ed)) return ARMR_GFX_PACK_STATE;
    }
    if(has_ext(ex,"GL_ANGLE_pack_reverse_row_order") && !is_zero(0x93a4)) return ARMR_GFX_PACK_STATE;
    if(has_ext(ex,"GL_MESA_pack_invert") && !is_zero(0x8758)) return ARMR_GFX_PACK_STATE;
    glReadPixels(0,0,(GLsizei)ext.width,(GLsizei)ext.height,GL_RGBA,GL_UNSIGNED_BYTE,dst);
    return glGetError()==GL_NO_ERROR ? ARMR_GFX_OK : ARMR_GFX_GL_ERROR;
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
