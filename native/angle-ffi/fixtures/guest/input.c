// SPDX-License-Identifier: MIT
/* Original queue protocol fixture, opaque NDK-compatible LP64 declarations.
   No host key capture. The host owns the injected test transitions. */
typedef struct AInputQueue AInputQueue;
typedef struct AInputEvent AInputEvent;
extern int AInputQueue_getEvent(AInputQueue*, AInputEvent**);
extern int AInputQueue_hasEvents(AInputQueue*);
extern int AInputQueue_preDispatchEvent(AInputQueue*, AInputEvent*);
extern void AInputQueue_finishEvent(AInputQueue*, AInputEvent*, int);
extern int AInputEvent_getType(const AInputEvent*);
extern int AInputEvent_getSource(const AInputEvent*);
extern int AKeyEvent_getAction(const AInputEvent*);
extern int AKeyEvent_getFlags(const AInputEvent*);
extern int AKeyEvent_getKeyCode(const AInputEvent*);
extern int AKeyEvent_getMetaState(const AInputEvent*);
extern int AKeyEvent_getRepeatCount(const AInputEvent*);
extern long long AKeyEvent_getDownTime(const AInputEvent*);
extern long long AKeyEvent_getEventTime(const AInputEvent*);
extern int AMotionEvent_getAction(const AInputEvent*);
typedef struct ALooper ALooper;
typedef struct ASensorManager ASensorManager;
typedef struct ASensor ASensor;
typedef struct ASensorEventQueue ASensorEventQueue;
typedef struct ASensorEvent ASensorEvent;
extern ALooper *ALooper_prepare(int);
extern ALooper *ALooper_forThread(void);
extern void ALooper_acquire(ALooper*);
extern void ALooper_release(ALooper*);
extern void ALooper_wake(ALooper*);
extern int ALooper_pollOnce(int,int*,int*,void**);
extern void AInputQueue_attachLooper(AInputQueue*,ALooper*,int,int(*)(int,int,void*),void*);
extern void AInputQueue_detachLooper(AInputQueue*);
extern ASensorManager *ASensorManager_getInstance(void);
extern long ASensorManager_getSensorList(ASensorManager*,const ASensor* const**);
extern const ASensor *ASensorManager_getDefaultSensor(ASensorManager*,int);
extern ASensorEventQueue *ASensorManager_createEventQueue(ASensorManager*,ALooper*,int,int(*)(int,int,void*),void*);
extern long ASensorEventQueue_getEvents(ASensorEventQueue*,ASensorEvent*,unsigned long);
extern int ASensorEventQueue_enableSensor(ASensorEventQueue*,const ASensor*);
static int key(AInputQueue *q,int code,int action,int repeat,int flags,long long start,long long time){
   AInputEvent *e=0;if(AInputQueue_getEvent(q,&e)!=0||!e)return 0;
   int pass=AInputEvent_getType(e)==1&&AInputEvent_getSource(e)==0x101&&AKeyEvent_getAction(e)==action&&AKeyEvent_getKeyCode(e)==code&&
       AKeyEvent_getRepeatCount(e)==repeat&&AKeyEvent_getFlags(e)==flags&&AKeyEvent_getMetaState(e)==0&&
       AKeyEvent_getDownTime(e)==start&&AKeyEvent_getEventTime(e)==time&&!AInputQueue_preDispatchEvent(q,e);
   AInputQueue_finishEvent(q,e,pass);return pass;
}
static int motion(AInputQueue *q,int action){
   AInputEvent *e=0;if(AInputQueue_getEvent(q,&e)!=0||!e)return 0;
   int pass=AInputEvent_getType(e)==2&&AInputEvent_getSource(e)==0x1002&&AMotionEvent_getAction(e)==action;
   AInputQueue_finishEvent(q,e,pass);return pass;
}
int armr_fixture_input(AInputQueue *q,unsigned phase){
    if(phase<3&&!AInputQueue_hasEvents(q))return 0;
    if(phase==0)return key(q,29,0,0,0,10,10)&&key(q,29,0,1,0,10,11)&&AInputQueue_hasEvents(q);
    if(phase==1)return key(q,29,1,0,0x20,10,13)&&!AInputQueue_hasEvents(q);
    if(phase==2)return motion(q,0)&&key(q,42,0,0,0,21,21)&&motion(q,1)&&key(q,42,1,0,0,21,23)&&!AInputQueue_hasEvents(q);
    if(phase==3){
        ALooper *l=ALooper_prepare(1);if(!l||ALooper_forThread()!=l)return 0;
        ALooper_acquire(l);ALooper_release(l);
        AInputQueue_attachLooper(q,l,77,0,(void*)0x76543210);
        int fd=99,events=88;void *data=(void*)0x1122;
        if(ALooper_pollOnce(0,&fd,&events,&data)!=-3||fd!=99||events!=88||data!=(void*)0x1122)return 0;
        ALooper_wake(l);if(ALooper_pollOnce(0,0,0,0)!=-1||ALooper_pollOnce(0,0,0,0)!=-3)return 0;
        ASensorManager *manager=ASensorManager_getInstance();
        const ASensor* const *list=(const ASensor* const*)0xdead;
        if(!manager||ASensorManager_getSensorList(manager,&list)!=0||list||ASensorManager_getDefaultSensor(manager,1)||
           ASensorManager_createEventQueue(manager,l,78,0,0)||ASensorEventQueue_getEvents(0,0,1)!=-22||ASensorEventQueue_enableSensor(0,0)!=-22)return 0;
        return 1;
    }
    if(phase==4){
        for(int action=0;action<2;action++){
            int fd=99,mask=88;void *data=0;
            if(ALooper_pollOnce(0,&fd,&mask,&data)!=77||fd!=-1||mask!=1||data!=(void*)0x76543210)return 0;
            if(!key(q,42,action,0,0,30,30+action))return 0;
        }
        return ALooper_pollOnce(0,0,0,0)==-3;
    }
    if(phase==5){
        AInputQueue_detachLooper(q);return ALooper_pollOnce(2,0,0,0)==-3;
    }
    return 0;
}
