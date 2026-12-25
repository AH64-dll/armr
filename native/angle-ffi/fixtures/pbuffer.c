// Test-only owned draw: two scissored solid rows on an actual GLES pbuffer.
// This is not evidence of an APK producing frames or of visible presentation.
#include <EGL/egl.h>
#include <GLES2/gl2.h>
#include <stdio.h>

static EGLDisplay d=EGL_NO_DISPLAY;
static EGLSurface s=EGL_NO_SURFACE;
static EGLContext c=EGL_NO_CONTEXT;
int fixture_open(void) {
    EGLint major=0,minor=0,count=0;
    EGLConfig cfg;
    const EGLint config[]={EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,
        EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,EGL_NONE};
    const EGLint pb[]={EGL_WIDTH,3,EGL_HEIGHT,2,EGL_NONE};
    const EGLint ca[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    d=eglGetDisplay(EGL_DEFAULT_DISPLAY);
    if(d==EGL_NO_DISPLAY || !eglInitialize(d,&major,&minor) || !eglBindAPI(EGL_OPENGL_ES_API) ||
       !eglChooseConfig(d,config,&cfg,1,&count) || count!=1)return 0;
    s=eglCreatePbufferSurface(d,cfg,pb);c=eglCreateContext(d,cfg,EGL_NO_CONTEXT,ca);
    if(s==EGL_NO_SURFACE || c==EGL_NO_CONTEXT || !eglMakeCurrent(d,s,s,c))return 0;
    printf("EGL %d.%d; renderer=%s; GL=%s\n",major,minor,glGetString(GL_RENDERER),glGetString(GL_VERSION));
    glViewport(0,0,3,2);glEnable(GL_SCISSOR_TEST);
    glScissor(0,0,3,1);glClearColor(1,0,0,1);glClear(GL_COLOR_BUFFER_BIT);
    glScissor(0,1,3,1);glClearColor(0,0,1,1);glClear(GL_COLOR_BUFFER_BIT);
    glDisable(GL_SCISSOR_TEST);return glGetError()==GL_NO_ERROR;
}
int fixture_alignment(int a){glPixelStorei(GL_PACK_ALIGNMENT,a);return glGetError()==GL_NO_ERROR;}
void fixture_unbind(void){(void)eglMakeCurrent(d,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT);}
void fixture_close(void){
    if(c!=EGL_NO_CONTEXT)(void)eglDestroyContext(d,c);
    if(s!=EGL_NO_SURFACE)(void)eglDestroySurface(d,s);
    if(d!=EGL_NO_DISPLAY)(void)eglTerminate(d);
}
