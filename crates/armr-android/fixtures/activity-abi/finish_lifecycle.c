/* MIT. NativeActivity_finish is posted, not a process fault or a reentrant
 * callback. Check caller continues, repeated requests coalesce, and the
 * second generation cannot finish itself through its stale predecessor. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
static uint8_t *live;static unsigned stages;
static ANativeActivity *last;
static void resumed(ANativeActivity *a){
    ANativeActivity_finish(a);ANativeActivity_finish(a);stages|=1;
}
static void pause_event(ANativeActivity *a){(void)a;if(stages==1)stages|=2;}
static void unqueue(ANativeActivity *a,AInputQueue *q){(void)a;if(q&&stages==3)stages|=4;}
static void loss(ANativeActivity *a,ANativeWindow *w){(void)a;if(w&&stages==7)stages|=8;}
static void stopped(ANativeActivity *a){(void)a;if(stages==15)stages|=16;}
static void destroyed(ANativeActivity *a){if(a==last && stages==31){free(live);live=0;}}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *s,size_t n){
    (void)s;(void)n;
    if(last){ANativeActivity_finish(last);return;}last=a;live=malloc(1);
    if(!live)return;
    ANativeActivityCallbacks *c=a->callbacks;c->onResume=resumed;c->onPause=pause_event;c->onInputQueueDestroyed=unqueue;
    c->onNativeWindowDestroyed=loss;c->onStop=stopped;c->onDestroy=destroyed;
}
