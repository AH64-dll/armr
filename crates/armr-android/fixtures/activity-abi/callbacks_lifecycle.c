/* MIT. All 16 real platform callback slots; no graphics or mock Java services. */
#include <android/native_activity.h>
#include <stdint.h>
#include <stdlib.h>
typedef struct {uint32_t seen; ANativeWindow *window; AInputQueue *input;} State;
#define S(a) ((State*)((a)->instance))
static void mark(ANativeActivity *a,int bit){if(S(a)) S(a)->seen|=(1u<<bit);}
#define EVENT(name,bit) static void name(ANativeActivity *a){mark(a,bit);}
EVENT(start,0) EVENT(resume,1) EVENT(pause_event,3) EVENT(stop_event,4) EVENT(config,14) EVENT(low,15)
static void focus(ANativeActivity *a,int has){if(has==1)mark(a,6);}
static void window(ANativeActivity *a,ANativeWindow *w){if(w){S(a)->window=w;mark(a,7);}}
static void size(ANativeActivity *a,ANativeWindow *w){if(w && w==S(a)->window)mark(a,8);}
static void redraw(ANativeActivity *a,ANativeWindow *w){if(w && w==S(a)->window)mark(a,9);}
static void loss(ANativeActivity *a,ANativeWindow *w){if(w && w==S(a)->window){mark(a,10);S(a)->window=0;}}
static void queue(ANativeActivity *a,AInputQueue *q){if(q){S(a)->input=q;mark(a,11);}}
static void unqueue(ANativeActivity *a,AInputQueue *q){if(q && q==S(a)->input){mark(a,12);S(a)->input=0;}}
static void rect(ANativeActivity *a,const ARect *r){if(r && r->left==1 && r->top==2 && r->right==19 && r->bottom==21)mark(a,13);}
static void *save(ANativeActivity *a,size_t *len){*len=0;mark(a,2);uint8_t *v=malloc(2);if(!v)return 0;v[0]=S(a)->seen;v[1]=S(a)->seen>>8;*len=2;return v;}
static void destroy(ANativeActivity *a){mark(a,5);if(S(a)->seen==65535 && !S(a)->window && !S(a)->input){free(S(a));a->instance=0;}}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity *a,void *s,size_t n){
 (void)s;(void)n; a->instance=calloc(1,sizeof(State));if(!a->instance)return;
 ANativeActivityCallbacks *v=a->callbacks;
 v->onStart=start;v->onResume=resume;v->onSaveInstanceState=save;v->onPause=pause_event;v->onStop=stop_event;v->onDestroy=destroy;v->onWindowFocusChanged=focus;
 v->onNativeWindowCreated=window;v->onNativeWindowResized=size;v->onNativeWindowRedrawNeeded=redraw;v->onNativeWindowDestroyed=loss;v->onInputQueueCreated=queue;
 v->onInputQueueDestroyed=unqueue;v->onContentRectChanged=rect;v->onConfigurationChanged=config;v->onLowMemory=low;
}
