// SPDX-License-Identifier: MIT
#include "armr_egl_session.h"
#include <EGL/egl.h>
#include <EGL/eglext.h>
#ifdef _WIN32
#include <EGL/eglext_angle.h>
#endif
#include <GLES2/gl2.h>
#include <stdlib.h>
#include <string.h>
static int32_t idle(void) { return eglGetCurrentContext()==EGL_NO_CONTEXT; }
static uintptr_t display(uint32_t kind, uintptr_t native_display) {
    PFNEGLGETPLATFORMDISPLAYEXTPROC get=(PFNEGLGETPLATFORMDISPLAYEXTPROC)eglGetProcAddress("eglGetPlatformDisplayEXT");
    if(!get)return 0;
#ifdef _WIN32
    if(kind==ARMR_D3D11){
        const EGLint a[]={EGL_PLATFORM_ANGLE_TYPE_ANGLE,EGL_PLATFORM_ANGLE_TYPE_D3D11_ANGLE,
            EGL_PLATFORM_ANGLE_DEVICE_TYPE_ANGLE,EGL_PLATFORM_ANGLE_DEVICE_TYPE_HARDWARE_ANGLE,EGL_NONE};
        return (uintptr_t)get(EGL_PLATFORM_ANGLE_ANGLE,(void *)native_display,a);
    }
#else
    // Explicit platform; never install a driver, launch a display server or
    // silently promote Mesa's surfaceless renderer to a visible display.
    if(kind==ARMR_MESA_HEADLESS && native_display==0)
        return (uintptr_t)get(EGL_PLATFORM_SURFACELESS_MESA,NULL,NULL);
    if(kind==ARMR_X11 && native_display)
        return (uintptr_t)get(EGL_PLATFORM_X11_KHR,(void *)native_display,NULL);
    if(kind==ARMR_WAYLAND && native_display)
        return (uintptr_t)get(EGL_PLATFORM_WAYLAND_KHR,(void *)native_display,NULL);
#endif
    return 0;
}
static int32_t init(uintptr_t d){return eglInitialize((EGLDisplay)d,NULL,NULL)==EGL_TRUE;}
static int32_t gles(void){return eglBindAPI(EGL_OPENGL_ES_API)==EGL_TRUE;}
static uintptr_t config(uintptr_t d,uint32_t pb,uint32_t visual){
    EGLDisplay ed=(EGLDisplay)d;
    const EGLint a[]={EGL_SURFACE_TYPE,pb?EGL_PBUFFER_BIT:EGL_WINDOW_BIT,
        EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,
        EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,EGL_DEPTH_SIZE,24,EGL_STENCIL_SIZE,8,EGL_NONE};
    EGLint n=0;
    if(!eglChooseConfig(ed,a,NULL,0,&n) || n<=0 || n>4096)return 0;
    EGLConfig *configs=(EGLConfig *)calloc((size_t)n,sizeof(*configs));
    if(!configs)return 0;
    EGLint count=0;uintptr_t chosen=0;
    if(eglChooseConfig(ed,a,configs,n,&count) && count>0 && count<=n){
        for(EGLint i=0;i<count;i++){
            EGLint id=0;
            if(!visual || (eglGetConfigAttrib(ed,configs[i],EGL_NATIVE_VISUAL_ID,&id) && (uint32_t)id==visual)){
                chosen=(uintptr_t)configs[i]; break;
            }
        }
    }
    free(configs); return chosen;
}
static uintptr_t surface(uintptr_t d,uintptr_t cfg,uintptr_t win,uint32_t w,uint32_t h){
    if(win)return (uintptr_t)eglCreateWindowSurface((EGLDisplay)d,(EGLConfig)cfg,(EGLNativeWindowType)win,NULL);
    if(w<1 || h<1 || w>4096 || h>4096)return 0;
    const EGLint a[]={EGL_WIDTH,(EGLint)w,EGL_HEIGHT,(EGLint)h,EGL_NONE};
    return (uintptr_t)eglCreatePbufferSurface((EGLDisplay)d,(EGLConfig)cfg,a);
}
static uintptr_t context(uintptr_t d,uintptr_t cfg){
    const EGLint a[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    return (uintptr_t)eglCreateContext((EGLDisplay)d,(EGLConfig)cfg,EGL_NO_CONTEXT,a);
}
static int32_t bind(uintptr_t d,uintptr_t s,uintptr_t c){
    return eglMakeCurrent((EGLDisplay)d,(EGLSurface)s,(EGLSurface)s,(EGLContext)c)==EGL_TRUE;
}
static int32_t configure(uintptr_t d,uintptr_t s,uint32_t vsync){
    EGLint w=0,h=0;
    if(!eglQuerySurface((EGLDisplay)d,(EGLSurface)s,EGL_WIDTH,&w) ||
       !eglQuerySurface((EGLDisplay)d,(EGLSurface)s,EGL_HEIGHT,&h) ||
       w<1 || h<1 || w>4096 || h>4096 || (vsync && !eglSwapInterval((EGLDisplay)d,1)))return 0;
    // Newly created private context; not changing state of any caller's context.
    glClearDepthf(1.0f); glClear(GL_DEPTH_BUFFER_BIT); glViewport(0,0,w,h);
    return glGetError()==GL_NO_ERROR;
}
static int32_t destroy_c(uintptr_t d,uintptr_t c){return eglDestroyContext((EGLDisplay)d,(EGLContext)c)==EGL_TRUE;}
static int32_t destroy_s(uintptr_t d,uintptr_t s){return eglDestroySurface((EGLDisplay)d,(EGLSurface)s)==EGL_TRUE;}
static int32_t term(uintptr_t d){return eglTerminate((EGLDisplay)d)==EGL_TRUE;}
const armr_egl_session_api_v1 *armr_egl_get_session_api_v1(void){
    static const armr_egl_session_api_v1 api={1,sizeof(armr_egl_session_api_v1),idle,
        display,init,gles,config,surface,context,bind,configure,destroy_c,destroy_s,term};
    return &api;
}
static int32_t config_attr(uintptr_t d,uintptr_t cfg,int32_t key,int32_t *value){
    EGLint v=0;if(!value || !eglGetConfigAttrib((EGLDisplay)d,(EGLConfig)cfg,key,&v))return 0;
    *value=(int32_t)v;return 1;
}
static int32_t surface_query(uintptr_t d,uintptr_t s,int32_t key,int32_t *value){
    EGLint v=0;if(!value || !eglQuerySurface((EGLDisplay)d,(EGLSurface)s,key,&v))return 0;
    *value=(int32_t)v;return 1;
}
const armr_egl_query_api_v1 *armr_egl_get_query_api_v1(void){
    static const armr_egl_query_api_v1 api={1,sizeof(armr_egl_query_api_v1),config_attr,surface_query};
    return &api;
}
static int32_t enumerate(uintptr_t d,uint32_t pb,uint32_t visual,uintptr_t *out,uint32_t cap,uint32_t *written){
    if(!d||!out||!written||!cap||cap>64)return 0;
    EGLDisplay ed=(EGLDisplay)d;
    const EGLint a[]={EGL_SURFACE_TYPE,pb?EGL_PBUFFER_BIT:EGL_WINDOW_BIT,
        EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,
        EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,EGL_DEPTH_SIZE,24,EGL_STENCIL_SIZE,8,EGL_NONE};
    EGLint n=0;*written=0;
    if(!eglChooseConfig(ed,a,NULL,0,&n)||n<=0||n>4096)return 0;
    EGLConfig *all=(EGLConfig*)calloc((size_t)n,sizeof(*all));if(!all)return 0;
    EGLint actual=0;int32_t ok=0;
    if(eglChooseConfig(ed,a,all,n,&actual)&&actual>0&&actual<=n){
        ok=1;
        for(EGLint i=0;i<actual&&*written<cap;i++){
            EGLint id=0,red=0,green=0,blue=0,alpha=0;
            if(!eglGetConfigAttrib(ed,all[i],EGL_RED_SIZE,&red)||!eglGetConfigAttrib(ed,all[i],EGL_GREEN_SIZE,&green)||
               !eglGetConfigAttrib(ed,all[i],EGL_BLUE_SIZE,&blue)||!eglGetConfigAttrib(ed,all[i],EGL_ALPHA_SIZE,&alpha)){ok=0;break;}
            // The private presentation ABI promises normalized RGBA8.
            if(red!=8||green!=8||blue!=8||alpha!=8)continue;
            if(!visual||(eglGetConfigAttrib(ed,all[i],EGL_NATIVE_VISUAL_ID,&id)&&(uint32_t)id==visual))out[(*written)++]=(uintptr_t)all[i];
        }
        ok=ok&&*written!=0;
    }
    free(all);return ok;
}
static int32_t ctx_query(uintptr_t d,uintptr_t c,int32_t k,int32_t *out){
    EGLint v=0;if(!out||!eglQueryContext((EGLDisplay)d,(EGLContext)c,k,&v))return 0;
    *out=(int32_t)v;return 1;
}
static int32_t interval(uintptr_t d,int32_t val){return eglSwapInterval((EGLDisplay)d,(EGLint)val)==EGL_TRUE;}
static int32_t wait_cmd(uint32_t mode,int32_t engine){
    if(mode==1)return eglWaitClient()==EGL_TRUE;
    if(mode==2)return eglWaitGL()==EGL_TRUE;
    if(mode==3&&engine==EGL_CORE_NATIVE_ENGINE)return eglWaitNative(engine)==EGL_TRUE;
    return 0;
}
static int32_t release_thread(void){return eglReleaseThread()==EGL_TRUE;}
static int32_t vendor(uintptr_t d,uint8_t *out,size_t cap,uint32_t *written){
    if(!out||!written||!cap||cap>1024)return 0;
    const char *name=eglQueryString((EGLDisplay)d,EGL_VENDOR);if(!name)return 0;
    size_t n=0;while(n<cap&&name[n])n++;if(!n||n==cap)return 0;
    memcpy(out,name,n+1);*written=(uint32_t)(n+1);return 1;
}
const armr_egl_control_api_v1 *armr_egl_get_control_api_v1(void){
    static const armr_egl_control_api_v1 api={1,sizeof(armr_egl_control_api_v1),enumerate,ctx_query,interval,wait_cmd,release_thread,vendor};return &api;
}
