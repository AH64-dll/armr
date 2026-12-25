// SPDX-License-Identifier: MIT
#include <stddef.h>
typedef struct ANativeWindow ANativeWindow;
extern int ANativeWindow_setBuffersGeometry(ANativeWindow*,int,int,int);
#include "egl_scene.h"
#include "instanced_scene.h"
int armr_fixture_cycle(unsigned phase,ANativeWindow *window){
    struct gl_scene g;if(!open_egl(&g,window))return 0;
    int ok=paint_instances(phase)&&eglSwapBuffers(g.d,g.s);
    release_egl(&g);return ok;
}
