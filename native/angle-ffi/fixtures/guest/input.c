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
    if(!AInputQueue_hasEvents(q))return 0;
    if(phase==0)return key(q,29,0,0,0,10,10)&&key(q,29,0,1,0,10,11)&&AInputQueue_hasEvents(q);
    if(phase==1)return key(q,29,1,0,0x20,10,13)&&!AInputQueue_hasEvents(q);
    if(phase==2)return motion(q,0)&&key(q,42,0,0,0,21,21)&&motion(q,1)&&key(q,42,1,0,0,21,23)&&!AInputQueue_hasEvents(q);
    return 0;
}
