// SPDX-License-Identifier: MIT
// Compile QA's actual EGL fixture scene into an ARM64 ELF, not a host repaint.
// This narrow test provides only the opaque ANativeWindow declaration used by
// that scene and links no Android SDK shim. It is not a NativeActivity APK test.
#include <stddef.h>
typedef struct ANativeWindow ANativeWindow;
extern int ANativeWindow_setBuffersGeometry(ANativeWindow *,int,int,int);
#include "egl_scene.h"
static EGLSurface prior_surface=EGL_NO_SURFACE;
int armr_fixture_cycle(unsigned phase,ANativeWindow *w){
    struct gl_scene g;
    if(!open_egl(&g,w))return 0;
    if(prior_surface!=EGL_NO_SURFACE &&
       (eglSwapBuffers(g.d,prior_surface)!=EGL_FALSE || eglGetError()!=EGL_BAD_SURFACE)){
        release_egl(&g);return 0;
    }
    prior_surface=g.s;
    paint_egl(&g,(int)phase);
    release_egl(&g);
    return 1;
}
