// Test-only owned draw: two scissored solid rows on a real GLES pbuffer.
// The Rust Session owns context creation/rollback/teardown. No game is loaded.
#include <GLES2/gl2.h>
#include <stdio.h>
void fixture_log_driver(void){printf("renderer=%s; GL=%s\n",glGetString(GL_RENDERER),glGetString(GL_VERSION));}
int fixture_alignment(int a){glPixelStorei(GL_PACK_ALIGNMENT,a);return glGetError()==GL_NO_ERROR;}
#include <EGL/egl.h>
static EGLDisplay held_d;
static EGLSurface held_s;
static EGLContext held_c;
int fixture_temporarily_unbind(void){
    held_d=eglGetCurrentDisplay();held_s=eglGetCurrentSurface(EGL_DRAW);held_c=eglGetCurrentContext();
    return eglMakeCurrent(held_d,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT)==EGL_TRUE;
}
int fixture_rebind(void){return eglMakeCurrent(held_d,held_s,held_s,held_c)==EGL_TRUE;}
