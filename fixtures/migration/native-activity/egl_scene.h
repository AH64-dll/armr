#ifndef ARMR_FIXTURE_EGL_SCENE_H
#define ARMR_FIXTURE_EGL_SCENE_H
/* Original ES2 acceptance scene. libandroid CPU-lock and EGL variants are separate routes. */
#include <EGL/egl.h>
#include <GLES2/gl2.h>
struct gl_scene { EGLDisplay d; EGLContext c; EGLSurface s; };
static void release_egl(struct gl_scene *g) {
    if(g->d!=EGL_NO_DISPLAY){
        (void)eglMakeCurrent(g->d,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT);
        if(g->c!=EGL_NO_CONTEXT) (void)eglDestroyContext(g->d,g->c);
        if(g->s!=EGL_NO_SURFACE) (void)eglDestroySurface(g->d,g->s);
        (void)eglTerminate(g->d);
    }
    *g=(struct gl_scene){EGL_NO_DISPLAY,EGL_NO_CONTEXT,EGL_NO_SURFACE};
}
static int open_egl(struct gl_scene *g, ANativeWindow *w) {
    *g=(struct gl_scene){eglGetDisplay(EGL_DEFAULT_DISPLAY),EGL_NO_CONTEXT,EGL_NO_SURFACE};
    EGLConfig cfg; EGLint count, format;
    const EGLint list[]={EGL_SURFACE_TYPE,EGL_WINDOW_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES2_BIT,
        EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_ALPHA_SIZE,8,EGL_NONE};
    const EGLint attrs[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
    if(g->d==EGL_NO_DISPLAY || !eglInitialize(g->d,NULL,NULL) ||
       !eglBindAPI(EGL_OPENGL_ES_API) || !eglChooseConfig(g->d,list,&cfg,1,&count) || count!=1 ||
       !eglGetConfigAttrib(g->d,cfg,EGL_NATIVE_VISUAL_ID,&format) ||
       ANativeWindow_setBuffersGeometry(w,0,0,format)!=0) {release_egl(g);return 0;}
    g->s=eglCreateWindowSurface(g->d,cfg,w,NULL);g->c=eglCreateContext(g->d,cfg,EGL_NO_CONTEXT,attrs);
    if(g->s==EGL_NO_SURFACE || g->c==EGL_NO_CONTEXT || !eglMakeCurrent(g->d,g->s,g->s,g->c)){
        release_egl(g);return 0;
    }
    return 1;
}
static void color(unsigned r,unsigned g,unsigned b){
    glClearColor((float)r/255.0f,(float)g/255.0f,(float)b/255.0f,1.0f);
    glClear(GL_COLOR_BUFFER_BIT);
}
static void paint_egl(struct gl_scene *g,int phase){
    EGLint w=0,h=0;
    if(g->s==EGL_NO_SURFACE || !eglQuerySurface(g->d,g->s,EGL_WIDTH,&w) ||
       !eglQuerySurface(g->d,g->s,EGL_HEIGHT,&h) || w<2 || h<2 || w>16384 || h>16384)return;
    EGLint cw=(w+3)/4,ch=(h+3)/4;
    glViewport(0,0,w,h);glDisable(GL_DITHER);glDisable(GL_SCISSOR_TEST);
    color(phase?201:22,phase?85:84,phase?38:151);
    glEnable(GL_SCISSOR_TEST);
    glScissor(0,h-ch,cw,ch);color(245,226,74);glScissor(w-cw,0,cw,ch);color(199,52,160);
    glDisable(GL_SCISSOR_TEST);
    if(glGetError()==GL_NO_ERROR)(void)eglSwapBuffers(g->d,g->s);
}
#endif
