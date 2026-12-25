// SPDX-License-Identifier: MIT -- source-owned EGL lifecycle fixture.
#include <EGL/egl.h>
#include <GLES2/gl2.h>
#include <stddef.h>
typedef struct ANativeWindow ANativeWindow;
extern int ANativeWindow_getWidth(ANativeWindow*);
extern void ANativeWindow_acquire(ANativeWindow*);
extern void ANativeWindow_release(ANativeWindow*);
extern int ANativeWindow_query(ANativeWindow*,int,int*);
static EGLConfig stale;
static int eq(const char *a,const char *b){if(!a||!b)return 0;while(*a&&*a==*b){a++;b++;}return *a==*b;}
int armr_fixture_cycle(unsigned phase,ANativeWindow *window){
    EGLDisplay d=eglGetDisplay(EGL_DEFAULT_DISPLAY);if(!d)return 0;
    EGLint major=0,minor=0,n=0,val=0;int ok=0;
    EGLSurface surf=EGL_NO_SURFACE;EGLContext ctx=EGL_NO_CONTEXT;
    if(!eglInitialize(d,&major,&minor)||major!=1||minor!=4||!eglBindAPI(EGL_OPENGL_ES_API))goto done;
    const char *vendor=eglQueryString(d,EGL_VENDOR);
    if(!vendor||!vendor[0]||!eq(eglQueryString(d,EGL_EXTENSIONS),"")||!eq(eglQueryString(d,EGL_CLIENT_APIS),"OpenGL_ES")||
       !eglQueryString(d,EGL_VERSION)||eglQueryString(d,EGL_VENDOR)!=vendor)goto done;
    if(eglQueryString(EGL_NO_DISPLAY,EGL_VENDOR)||eglGetError()!=EGL_BAD_DISPLAY)goto done;
    if(eglQueryString(d,-1)||eglGetError()!=EGL_BAD_PARAMETER)goto done;
    if(!eglGetConfigs(d,0,0,&n)||n<2||n>64)goto done;
    EGLConfig first[2]={0,(EGLConfig)(size_t)0x12345};
    if(!eglGetConfigs(d,first,1,&n)||n!=1||!first[0]||first[1]!=(EGLConfig)(size_t)0x12345)goto done;
    if(stale){if(eglGetConfigAttrib(d,stale,EGL_SAMPLES,&val)||eglGetError()!=EGL_BAD_CONFIG)goto done;}
    const EGLint impossible[]={EGL_SURFACE_TYPE,EGL_WINDOW_BIT,EGL_SAMPLES,1024,EGL_NONE};
    if(!eglChooseConfig(d,impossible,0,0,&n)||n!=0)goto done;
    const EGLint attrs[]={EGL_SURFACE_TYPE,EGL_WINDOW_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,EGL_SAMPLE_BUFFERS,1,EGL_SAMPLES,4,EGL_NONE};
    EGLConfig cfg=0;if(!eglChooseConfig(d,attrs,&cfg,1,&n)||n!=1||!cfg)goto done;
    stale=cfg;EGLint samples=0,interval=0,configid=0;
    if(!eglGetConfigAttrib(d,cfg,EGL_SAMPLES,&samples)||samples<4||!eglGetConfigAttrib(d,cfg,EGL_CONFIG_ID,&configid)||
       !eglGetConfigAttrib(d,cfg,EGL_MIN_SWAP_INTERVAL,&interval))goto done;
    surf=eglCreateWindowSurface(d,cfg,(EGLNativeWindowType)window,0);if(!surf)goto done;
    const EGLint context[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    if(first[0]!=cfg){if(eglCreateContext(d,first[0],EGL_NO_CONTEXT,context)||eglGetError()!=EGL_BAD_MATCH)goto done;}
    ctx=eglCreateContext(d,cfg,EGL_NO_CONTEXT,context);if(!ctx||!eglMakeCurrent(d,surf,surf,ctx))goto done;
    if(!eglQueryContext(d,ctx,EGL_CONTEXT_CLIENT_VERSION,&val)||val!=2||
       !eglQueryContext(d,ctx,EGL_CONFIG_ID,&val)||val!=configid)goto done;
    glGetIntegerv(GL_SAMPLES,&val);if(val!=samples)goto done;
    if(!eglSwapInterval(d,interval)||!eglWaitClient()||!eglWaitGL()||!eglWaitNative(EGL_CORE_NATIVE_ENGINE))goto done;
    if(eglSwapInterval(d,-1)||eglGetError()!=EGL_BAD_PARAMETER)goto done;
    GLuint texture=0;glGenTextures(1,&texture);glBindTexture(GL_TEXTURE_2D,texture);
    glDisable(GL_DITHER);glClearColor(phase?0:1,0,phase?1:0,1);glClear(GL_COLOR_BUFFER_BIT);
    glEnable(GL_SCISSOR_TEST);glScissor(0,0,1,1);glPixelStorei(GL_PACK_ALIGNMENT,8);
    unsigned char crop[32]={0};crop[0]=49;crop[12]=79;
    glReadPixels(8,8,3,2,GL_RGBA,GL_UNSIGNED_BYTE,crop);
    if(glGetError()!=GL_INVALID_OPERATION||crop[0]!=49||crop[12]!=79)goto done;
    glGetIntegerv(GL_TEXTURE_BINDING_2D,&val);if((GLuint)val!=texture||!glIsEnabled(GL_SCISSOR_TEST))goto done;
    glGetIntegerv(GL_PACK_ALIGNMENT,&val);if(val!=8)goto done;
    if(!eglReleaseThread()||eglGetCurrentDisplay()||eglGetCurrentContext()||eglGetCurrentSurface(EGL_DRAW))goto done;
    if(!eglMakeCurrent(d,surf,surf,ctx))goto done;
    glGetIntegerv(GL_TEXTURE_BINDING_2D,&val);if((GLuint)val!=texture||!glIsEnabled(GL_SCISSOR_TEST))goto done;
    glGetIntegerv(GL_SAMPLES,&val);if(val!=samples)goto done;
    if(eglSwapBuffers(d,surf)||eglGetError()!=EGL_BAD_MATCH)goto done;
    if(!glIsEnabled(GL_SCISSOR_TEST))goto done;
    glDeleteTextures(1,&texture);
    if(!eglMakeCurrent(d,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT)||!eglDestroyContext(d,ctx)||!eglDestroySurface(d,surf))goto done;
    ctx=EGL_NO_CONTEXT;surf=EGL_NO_SURFACE;
    /* Separately request a zero-sample config by explicitly checking
       actual native counts; the adapter must never auto-downgrade an MSAA request. */
    EGLConfig all[64];if(!eglGetConfigs(d,all,64,&n))goto done;
    EGLConfig single=0;for(EGLint i=0;i<n;i++){if(eglGetConfigAttrib(d,all[i],EGL_SAMPLES,&val)&&val==0){single=all[i];break;}}
    if(!single)goto done;
    surf=eglCreateWindowSurface(d,single,(EGLNativeWindowType)window,0);ctx=eglCreateContext(d,single,EGL_NO_CONTEXT,context);
    if(!surf||!ctx||!eglMakeCurrent(d,surf,surf,ctx))goto done;
    ANativeWindow_acquire(window);
    if(ANativeWindow_query(window,0,&val)||val!=16||ANativeWindow_query(window,1,&val)||val!=16||
       ANativeWindow_query(window,3,&val)||val!=1)goto done;
    val=0x321;if(ANativeWindow_query(window,999,&val)!=-95||val!=0x321)goto done;
    ANativeWindow_release(window);
    glGetIntegerv(GL_SAMPLES,&val);if(val!=0)goto done;
    glDisable(GL_DITHER);glClearColor(phase?0:1,0,phase?1:0,1);glClear(GL_COLOR_BUFFER_BIT);
    if(glGetError()||!eglSwapBuffers(d,surf))goto done;
    if(!eglMakeCurrent(d,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT)||!eglDestroyContext(d,ctx)||!eglDestroySurface(d,surf))goto done;
    ctx=EGL_NO_CONTEXT;surf=EGL_NO_SURFACE;
    const EGLint pattrs[]={EGL_WIDTH,3,EGL_HEIGHT,2,EGL_NONE};
    surf=eglCreatePbufferSurface(d,single,pattrs);ctx=eglCreateContext(d,single,EGL_NO_CONTEXT,context);
    if(!surf||!ctx||!eglMakeCurrent(d,surf,surf,ctx))goto done;
    if(!eglQuerySurface(d,surf,EGL_WIDTH,&val)||val!=3||!eglQuerySurface(d,surf,EGL_HEIGHT,&val)||val!=2||ANativeWindow_getWidth(window)>=0)goto done;
    glDisable(GL_DITHER);glClearColor(0,1,1,1);glClear(GL_COLOR_BUFFER_BIT);
    unsigned char px[4]={0};glReadPixels(2,1,1,1,GL_RGBA,GL_UNSIGNED_BYTE,px);
    if(px[0]||px[1]!=255||px[2]!=255||px[3]!=255||glGetError()||!eglSwapBuffers(d,surf))goto done;
    ok=1;
 done:
    eglMakeCurrent(d,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT);
    if(ctx)eglDestroyContext(d,ctx);if(surf)eglDestroySurface(d,surf);
    eglTerminate(d);return ok;
}
