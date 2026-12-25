/* MIT. Declarations for an offline activity.c ABI test, not an Android SDK.
   ANativeActivity and the callback table are NOT mirrored here: the build
   requires AOSP's original native_activity.h pinned in build.py. */
#pragma once
typedef __SIZE_TYPE__ size_t;
typedef __INT64_TYPE__ int64_t; typedef __UINT64_TYPE__ uint64_t;
typedef __INTPTR_TYPE__ intptr_t; typedef __UINTPTR_TYPE__ uintptr_t;
typedef __INT32_TYPE__ int32_t; typedef __UINT32_TYPE__ uint32_t;
typedef __UINT8_TYPE__ uint8_t;
#define NULL ((void*)0)
#define SIZE_MAX __SIZE_MAX__
typedef struct JavaVM_ JavaVM; typedef struct JNIEnv_ JNIEnv; typedef void *jobject;
typedef struct AAssetManager AAssetManager; typedef struct ANativeWindow ANativeWindow;
typedef struct AInputQueue AInputQueue; typedef struct AInputEvent AInputEvent; typedef struct ALooper ALooper;
typedef struct ARect { int32_t left, top, right, bottom; } ARect;
typedef struct ANativeWindow_Buffer { int32_t width,height,stride,format;void *bits;uint32_t reserved[6]; } ANativeWindow_Buffer;
_Static_assert(sizeof(ANativeWindow_Buffer)==48 && __builtin_offsetof(ANativeWindow_Buffer,bits)==16,"LP64 buffer ABI");
enum { WINDOW_FORMAT_RGBA_8888=1, AINPUT_EVENT_TYPE_MOTION=2, AMOTION_EVENT_ACTION_MASK=255, AMOTION_EVENT_ACTION_UP=1, ALOOPER_POLL_CALLBACK=-2 };
int32_t ANativeWindow_lock(ANativeWindow*,ANativeWindow_Buffer*,ARect*);
int32_t ANativeWindow_unlockAndPost(ANativeWindow*);
int32_t ANativeWindow_setBuffersGeometry(ANativeWindow*,int32_t,int32_t,int32_t);
ALooper* ALooper_forThread(void);void AInputQueue_attachLooper(AInputQueue*,ALooper*,int,int(*)(int,int,void*),void*);
void AInputQueue_detachLooper(AInputQueue*);int32_t AInputQueue_getEvent(AInputQueue*,AInputEvent**);
int32_t AInputQueue_preDispatchEvent(AInputQueue*,AInputEvent*);void AInputQueue_finishEvent(AInputQueue*,AInputEvent*,int);
int32_t AInputEvent_getType(const AInputEvent*);int32_t AMotionEvent_getAction(const AInputEvent*);
void *malloc(size_t);void *calloc(size_t,size_t);void free(void*);
int memcmp(const void*,const void*,size_t);void *memcpy(void*,const void*,size_t);
