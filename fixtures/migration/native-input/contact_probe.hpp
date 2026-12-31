// Optional probe for an ARMR-owned Android APK, not part of the runtime.
// Each value is obtained from Android NDK public APIs inside the real guest.
#include <android/input.h>
#include <android/log.h>
static void log_contact_event(AInputEvent* e) {
    const auto kind=AInputEvent_getType(e),source=AInputEvent_getSource(e),device=AInputEvent_getDeviceId(e);
    if(source==AINPUT_SOURCE_GAMEPAD && kind==AINPUT_EVENT_TYPE_KEY){
        __android_log_print(ANDROID_LOG_INFO,"PAD","key device=%d code=%d action=%d flags=%d",
            device,AKeyEvent_getKeyCode(e),AKeyEvent_getAction(e),AKeyEvent_getFlags(e));
        return;
    }
    if(source==AINPUT_SOURCE_JOYSTICK && kind==AINPUT_EVENT_TYPE_MOTION){
        const auto axis=[&](int a){const float f=1000*AMotionEvent_getAxisValue(e,a,0);return int(f+(f<0?-0.5f:0.5f));};
        __android_log_print(ANDROID_LOG_INFO,"PAD","motion device=%d count=%d x=%d y=%d z=%d rz=%d hat=%d,%d brake=%d gas=%d lt=%d rt=%d",device,int(AMotionEvent_getPointerCount(e)),
            axis(AMOTION_EVENT_AXIS_X),axis(AMOTION_EVENT_AXIS_Y),axis(AMOTION_EVENT_AXIS_Z),axis(AMOTION_EVENT_AXIS_RZ),
            axis(AMOTION_EVENT_AXIS_HAT_X),axis(AMOTION_EVENT_AXIS_HAT_Y),axis(AMOTION_EVENT_AXIS_BRAKE),axis(AMOTION_EVENT_AXIS_GAS),
            axis(AMOTION_EVENT_AXIS_LTRIGGER),axis(AMOTION_EVENT_AXIS_RTRIGGER));
        return;
    }
    if(kind!=AINPUT_EVENT_TYPE_MOTION)return;
    const auto count=AMotionEvent_getPointerCount(e), hist=AMotionEvent_getHistorySize(e);
    const auto action=AMotionEvent_getAction(e);
    __android_log_print(ANDROID_LOG_INFO,"CHORD","event=%d count=%u history=%u down=%lld time=%lld",action,(unsigned)count,(unsigned)hist,
        (long long)AMotionEvent_getDownTime(e),(long long)AMotionEvent_getEventTime(e));
    for(size_t i=0;i<count;++i){
        const auto x=AMotionEvent_getX(e,i),y=AMotionEvent_getY(e,i),pressure=AMotionEvent_getPressure(e,i);
        __android_log_print(ANDROID_LOG_INFO,"CHORD","i=%u id=%d x=%d y=%d p=%d axis_ok=%d",(unsigned)i,AMotionEvent_getPointerId(e,i),
           (int)(x+.5f),(int)(y+.5f),(int)(100*pressure+.5f),x==AMotionEvent_getAxisValue(e,AMOTION_EVENT_AXIS_X,i)&&pressure==AMotionEvent_getAxisValue(e,AMOTION_EVENT_AXIS_PRESSURE,i));
        for(size_t t=0;t<hist;++t){
            __android_log_print(ANDROID_LOG_INFO,"CHORD","history=%u i=%u x=%d y=%d p=%d time=%lld",(unsigned)t,(unsigned)i,
             (int)(AMotionEvent_getHistoricalX(e,i,t)+.5f),(int)(AMotionEvent_getHistoricalY(e,i,t)+.5f),
             (int)(100*AMotionEvent_getHistoricalPressure(e,i,t)+.5f),(long long)AMotionEvent_getHistoricalEventTime(e,t));
        }
    }
}
