/* MIT. Synthetic Android NativeActivity. No Java, GMS, internet, accounts or external assets. */
#include <android/input.h>
#include <android/looper.h>
#include <android/native_activity.h>
#include <android/native_window.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#ifdef ARMR_EGL_VARIANT
#include "egl_scene.h"
#else
#include "pattern.h"
#endif

struct scene { ANativeWindow *window; AInputQueue *input; int resumed, phase;
#ifdef ARMR_EGL_VARIANT
    struct gl_scene egl;
#endif
};
static void paint(struct scene *s) {
    if (!s || !s->window || !s->resumed) return;
#ifdef ARMR_EGL_VARIANT
    paint_egl(&s->egl,s->phase);
#else
    ANativeWindow_Buffer b;
    if (ANativeWindow_lock(s->window,&b,NULL)!=0) return;
    if (b.format==WINDOW_FORMAT_RGBA_8888)
        (void)armr_fixture_draw(b.bits,b.width,b.height,b.stride,(unsigned)s->phase);
    (void)ANativeWindow_unlockAndPost(s->window);
#endif
}
static void window_created(ANativeActivity *a,ANativeWindow *w) {
    struct scene *s=a->instance;
#ifdef ARMR_EGL_VARIANT
    if(s->window) release_egl(&s->egl);
    if(!open_egl(&s->egl,w)) {s->window=NULL;return;}
#else
    if (ANativeWindow_setBuffersGeometry(w,0,0,WINDOW_FORMAT_RGBA_8888)!=0) return;
#endif
    s->window=w; paint(s);
}
static void window_changed(ANativeActivity *a,ANativeWindow *w) {
    struct scene *s=a->instance; if (s->window==w) paint(s);
}
static void window_destroyed(ANativeActivity *a,ANativeWindow *w) {
    struct scene *s=a->instance;
    if (s->window==w) {
#ifdef ARMR_EGL_VARIANT
        release_egl(&s->egl);
#endif
        s->window=NULL;
    }
}
static void resumed(ANativeActivity *a) {
    struct scene *s=a->instance; s->resumed=1; paint(s);
}
static void paused(ANativeActivity *a) { ((struct scene *)a->instance)->resumed=0; }
static int drain_input(int fd,int events,void *user) {
    (void)fd; (void)events;
    struct scene *s=user;
    if (!s || !s->input) return 0;
    AInputEvent *event=NULL;
    while (AInputQueue_getEvent(s->input,&event)>=0) {
        if (AInputQueue_preDispatchEvent(s->input,event)) continue;
        const int motion=AInputEvent_getType(event)==AINPUT_EVENT_TYPE_MOTION;
        if (motion && s->resumed &&
            (AMotionEvent_getAction(event)&AMOTION_EVENT_ACTION_MASK)==AMOTION_EVENT_ACTION_UP) {
            s->phase^=1; paint(s);
        }
        AInputQueue_finishEvent(s->input,event,motion);
    }
    return 1;
}
static void input_destroyed(ANativeActivity *a,AInputQueue *q) {
    struct scene *s=a->instance;
    if(s->input==q){ AInputQueue_detachLooper(q); s->input=NULL; }
}
static void input_created(ANativeActivity *a,AInputQueue *q) {
    struct scene *s=a->instance;
    if(s->input) input_destroyed(a,s->input);
    ALooper *looper=ALooper_forThread();
    if(!looper) return;
    s->input=q;
    AInputQueue_attachLooper(q,looper,ALOOPER_POLL_CALLBACK,drain_input,s);
}
static void *save(ANativeActivity *a,size_t *size) {
    const struct scene *s=a->instance;
    *size=0; uint8_t *result=malloc(5);
    if(!result) return NULL;
    memcpy(result,"AQ1!",4);result[4]=(uint8_t)s->phase;*size=5;
    return result;
}
static void destroy(ANativeActivity *a) {
    struct scene *s=a->instance;
    if(s->input) input_destroyed(a,s->input);
    if(s->window) window_destroyed(a,s->window);
    a->instance=NULL; free(s);
}
__attribute__((visibility("default")))
void ANativeActivity_onCreate(ANativeActivity *a,void *saved,size_t size) {
    struct scene *s=calloc(1,sizeof *s);
    if(!s) { ANativeActivity_finish(a); return; }
    if(saved && size==5 && memcmp(saved,"AQ1!",4)==0 && ((uint8_t *)saved)[4]<=1)
        s->phase=((uint8_t *)saved)[4];
    a->instance=s;
    a->callbacks->onResume=resumed; a->callbacks->onPause=paused;
    a->callbacks->onSaveInstanceState=save; a->callbacks->onDestroy=destroy;
    a->callbacks->onNativeWindowCreated=window_created;
    a->callbacks->onNativeWindowRedrawNeeded=window_changed;
    a->callbacks->onNativeWindowResized=window_changed; a->callbacks->onNativeWindowDestroyed=window_destroyed;
    a->callbacks->onInputQueueCreated=input_created; a->callbacks->onInputQueueDestroyed=input_destroyed;
}
