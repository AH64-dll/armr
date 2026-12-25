/* MIT. Original headless combined owner/worker/graphics/input diagnostic.
   Never installed as an APK. No external content, services or accounts. */
#include <android/native_activity.h>
#include <android/input.h>
#include <android/looper.h>
#include <android/native_window.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
/* Shared header also contains its standalone corner-pattern renderer. */
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunused-function"
#include "../../../../fixtures/migration/native-activity/egl_scene.h"
#pragma clang diagnostic pop
#include "../guest/instanced_scene.h"

typedef const void *const *Table;
#define CALL(type,obj,n) ((type)((*(const Table *)(obj))[n]))
enum { V16=0x10006 };
typedef int(*GetEnv)(void*,void**,int);
typedef int(*Attach)(void*,void**,const void*);
typedef int(*Detach)(void*);
typedef void*(*Find)(void*,const char*);
typedef void*(*Ref)(void*,void*);
typedef unsigned char(*Same)(void*,void*,void*);
extern int pthread_create(uintptr_t*,const void*,void*(*)(void*),void*);
extern int pthread_join(uintptr_t,void**);
typedef struct AAsset AAsset;
extern AAsset *AAssetManager_open(AAssetManager*,const char*,int);
extern int AAsset_read(AAsset*,void*,size_t);
extern int64_t AAsset_getLength64(AAsset*);
extern void AAsset_close(AAsset*);
extern int open(const char*,int,...);
extern intptr_t read(int,void*,size_t);
extern int close(int);
extern double pow(double,double);

static int load_owned_inputs(ANativeActivity *a){
    /* These exact markers are created by the Rust source/runner, never by
       opening an arbitrary host path. File namespace is guest-only. */
    char asset[12]={0}, file[12]={0};
    AAsset *h=AAssetManager_open(a->assetManager,"marker.bin",2);
    if(!h)return 0;
    int good=AAsset_getLength64(h)==sizeof asset &&
        AAsset_read(h,asset,sizeof asset)==sizeof asset &&
        AAsset_read(h,asset,1)==0 &&
        memcmp(asset,"ARMR-ASSET!!",sizeof asset)==0;
    AAsset_close(h);
    if(!good)return 0;
    int fd=open("/app/fixture.txt",0);
    if(fd<0)return 0;
    good=read(fd,file,sizeof file)==sizeof file &&
        read(fd,file,1)==0 && memcmp(file,"ARMR-FILE!!!",sizeof file)==0;
    if(close(fd)||!good)return 0;
    int missing=open("/app/not-granted.txt",0);
    if(missing>=0){(void)close(missing);return 0;}
    /* -fno-builtin plus volatile operands forces the actual AAPCS64 import. */
    volatile double base=2.0,exp=3.0;
    return pow(base,exp)==8.0;
}

struct scene {
    ANativeActivity *owner; ANativeWindow *window; AInputQueue *queue;
    struct gl_scene egl;
    uintptr_t worker; unsigned phase,painted,joined,resumed,seed,negative,failed;
};
static void *vm;
static unsigned clean;
static void *worker_main(void *arg){
    struct scene *s=arg;void *env=0;
    if(!s||!s->owner||s->owner->vm!=vm||CALL(GetEnv,vm,6)(vm,&env,V16)!=-2||env||
       CALL(Attach,vm,4)(vm,&env,0)||!env||env==s->owner->env)return 0;
    void *cls=CALL(Ref,env,31)(env,s->owner->clazz);
    void *expected=CALL(Find,env,6)(env,"android/app/NativeActivity");
    if(!cls||!expected||!CALL(Same,env,24)(env,cls,expected))return 0;
    /* Deliberate negative mode: a guest worker must not call primary-owned
       graphics imports. A permissive fake success is observable by marker. */
    if(s->negative){(void)glGetError();s->seed=99;}
    else if(load_owned_inputs(s->owner)){s->seed=1;}else{return 0;}
    if(CALL(Detach,vm,5)(vm))return 0;
    return (void*)(uintptr_t)0x41;
}
static void paint(struct scene *s){
    if(!s||!s->joined||!s->resumed||!s->window||s->failed)return;
    if(!paint_instances(s->phase)||!eglSwapBuffers(s->egl.d,s->egl.s)){s->failed=1;return;}
    s->painted++;
}
static void start(ANativeActivity *a){
    struct scene *s=a->instance;
    if(!s||s->worker||pthread_create(&s->worker,0,worker_main,s)) {if(s)s->failed=1;}
}
static void resume(ANativeActivity *a){
    struct scene *s=a->instance;void *ret=0;
    if(!s||!s->worker||pthread_join(s->worker,&ret)||(uintptr_t)ret!=0x41||s->seed!=1){
        if(s)s->failed=1;
        return;
    }
    s->worker=0;s->joined=1;s->phase=s->seed;s->resumed=1;paint(s);
}
static void pause(ANativeActivity *a){struct scene *s=a->instance;if(s)s->resumed=0;}
static void window_created(ANativeActivity *a,ANativeWindow *w){
    struct scene *s=a->instance;
    /* The real worker must already be joined, before any device work. */
    if(!s||!s->joined||s->failed||s->window||!open_egl(&s->egl,w)){if(s)s->failed=1;
        return;}
    s->window=w;paint(s);
}
static void window_destroyed(ANativeActivity *a,ANativeWindow *w){
    struct scene *s=a->instance;
    if(s&&s->window==w){release_egl(&s->egl);s->window=0;}
}
static int input(int fd,int events,void *user){
    (void)fd;(void)events;struct scene *s=user;
    if(!s||!s->queue)return 0;
    AInputEvent *e=0;
    while(AInputQueue_getEvent(s->queue,&e)>=0){
        if(AInputQueue_preDispatchEvent(s->queue,e))continue;
        int motion=AInputEvent_getType(e)==AINPUT_EVENT_TYPE_MOTION;
        if(motion&&s->resumed&&(AMotionEvent_getAction(e)&AMOTION_EVENT_ACTION_MASK)==AMOTION_EVENT_ACTION_UP){
            s->phase^=1;paint(s);
        }
        AInputQueue_finishEvent(s->queue,e,motion);
    }
    return 1;
}
static void input_created(ANativeActivity *a,AInputQueue *q){
    struct scene *s=a->instance;ALooper*l=ALooper_forThread();
    if(!s||!l||s->queue){if(s)s->failed=1;
        return;}
    s->queue=q;AInputQueue_attachLooper(q,l,ALOOPER_POLL_CALLBACK,input,s);
}
static void input_destroyed(ANativeActivity *a,AInputQueue *q){
    struct scene *s=a->instance;if(s&&s->queue==q){AInputQueue_detachLooper(q);s->queue=0;}
}
static void *save(ANativeActivity *a,size_t *n){
    struct scene*s=a->instance;*n=0;
    if(!s||s->failed||!s->joined||s->worker||s->painted>255)return 0;
    uint8_t *b=malloc(5);if(!b)return 0;
    b[0]='S';b[1]='G';b[2]=(uint8_t)s->seed;b[3]=(uint8_t)s->phase;b[4]=(uint8_t)s->painted;*n=5;return b;
}
static void destroy(ANativeActivity *a){
    struct scene*s=a->instance;if(!s)return;
    if(s->failed||!s->joined||s->worker||s->window||s->queue||s->resumed||s->painted!=2)__builtin_trap();
    clean=1;a->instance=0;free(s);
}
__attribute__((visibility("default"))) int JNI_OnLoad(void *v,void *reserved){
    if(!v||reserved)return -1;
    void*env=0;
    if(CALL(GetEnv,v,6)(v,&env,V16)||!env)return -1;
    vm=v;return V16;
}
__attribute__((visibility("default"))) void JNI_OnUnload(void *v,void *reserved){
    void*env=0;if(v!=vm||reserved||clean!=1||CALL(GetEnv,v,6)(v,&env,V16)||!env)__builtin_trap();
    clean=2;
}
__attribute__((visibility("default"))) void ANativeActivity_onCreate(ANativeActivity*a,void*saved,size_t n){
    if(!a||a->vm!=vm||!a->env||!a->clazz||!a->assetManager||clean)return;
    struct scene*s=calloc(1,sizeof *s);if(!s)return;
    s->owner=a;s->negative=n==1&&saved&&*(const uint8_t*)saved==0xfd;
    a->instance=s;
    a->callbacks->onStart=start;a->callbacks->onResume=resume;a->callbacks->onPause=pause;
    a->callbacks->onNativeWindowCreated=window_created;a->callbacks->onNativeWindowDestroyed=window_destroyed;
    a->callbacks->onInputQueueCreated=input_created;a->callbacks->onInputQueueDestroyed=input_destroyed;
    a->callbacks->onSaveInstanceState=save;a->callbacks->onDestroy=destroy;
}
