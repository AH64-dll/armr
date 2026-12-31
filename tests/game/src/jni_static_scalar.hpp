#pragma once
#include <jni.h>
#include <android/log.h>
#include <cstdarg>
#include <cstdint>
#include <time.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <cstring>
#include <cerrno>

namespace armr_testgame {
inline jbyte StaticByteV(JNIEnv* e,jclass c,jmethodID m,...) {
    va_list l;va_start(l,m);auto v=e->CallStaticByteMethodV(c,m,l);va_end(l);return v;
}
inline jchar StaticCharV(JNIEnv* e,jclass c,jmethodID m,...) {
    va_list l;va_start(l,m);auto v=e->CallStaticCharMethodV(c,m,l);va_end(l);return v;
}
inline jshort StaticShortV(JNIEnv* e,jclass c,jmethodID m,...) {
    va_list l;va_start(l,m);auto v=e->CallStaticShortMethodV(c,m,l);va_end(l);return v;
}
inline jint StaticIntV(JNIEnv* e,jclass c,jmethodID m,...) {
    va_list l;va_start(l,m);auto v=e->CallStaticIntMethodV(c,m,l);va_end(l);return v;
}
inline jlong StaticLongV(JNIEnv* e,jclass c,jmethodID m,...) {
    va_list l;va_start(l,m);auto v=e->CallStaticLongMethodV(c,m,l);va_end(l);return v;
}
inline jboolean StaticBooleanV(JNIEnv* e,jclass c,jmethodID m,...) {
    va_list l;va_start(l,m);auto v=e->CallStaticBooleanMethodV(c,m,l);va_end(l);return v;
}
inline bool UseStaticScalars(JNIEnv* e) {
    if(e->PushLocalFrame(16)!=JNI_OK)return false;
    const bool ok=[&](){
        auto bytes=e->FindClass("java/lang/Byte"), shorts=e->FindClass("java/lang/Short");
        auto chars=e->FindClass("java/lang/Character"), math=e->FindClass("java/lang/Math");
        auto boolean=e->FindClass("java/lang/Boolean"), floats=e->FindClass("java/lang/Float");
        if(!bytes||!shorts||!chars||!math||!boolean||!floats)return false;
        auto parse=e->GetStaticMethodID(bytes,"parseByte","(Ljava/lang/String;)B");
        auto flip=e->GetStaticMethodID(shorts,"reverseBytes","(S)S");
        auto swap=e->GetStaticMethodID(chars,"reverseBytes","(C)C");
        auto min=e->GetStaticMethodID(math,"min","(II)I");
        auto max=e->GetStaticMethodID(math,"max","(JJ)J");
        auto logic=e->GetStaticMethodID(boolean,"logicalXor","(ZZ)Z");
        auto raw=e->GetStaticMethodID(floats,"floatToRawIntBits","(F)I");
        auto number=e->NewStringUTF("-123");
        if(!parse||!flip||!swap||!min||!max||!logic||!raw||!number||e->ExceptionCheck())return false;
        jvalue a[2]{};a[0].l=number;
        if(e->functions->CallStaticByteMethod(e,bytes,parse,number)!=-123||
           StaticByteV(e,bytes,parse,number)!=-123||e->CallStaticByteMethodA(bytes,parse,a)!=-123)return false;
        a[0].j=-1;a[0].s=static_cast<jshort>(0x80ff);
        const auto reversed=static_cast<jshort>(0xff80);
        if(e->functions->CallStaticShortMethod(e,shorts,flip,static_cast<jshort>(0x80ff))!=reversed||
           StaticShortV(e,shorts,flip,static_cast<jshort>(0x80ff))!=reversed||
           e->CallStaticShortMethodA(shorts,flip,a)!=reversed)return false;
        a[0].j=-1;a[0].c=0x1234;
        if(e->functions->CallStaticCharMethod(e,chars,swap,static_cast<jchar>(0x1234))!=0x3412||
           StaticCharV(e,chars,swap,static_cast<jchar>(0x1234))!=0x3412||
           e->CallStaticCharMethodA(chars,swap,a)!=0x3412)return false;
        a[0].j=-1;a[0].i=-513;a[1].j=-1;a[1].i=123;
        if(e->functions->CallStaticIntMethod(e,math,min,-513,123)!=-513||
           StaticIntV(e,math,min,-513,123)!=-513||e->CallStaticIntMethodA(math,min,a)!=-513)return false;
        a[0].j=-1234567890123LL;a[1].j=1234567890123LL;
        if(e->functions->CallStaticLongMethod(e,math,max,a[0].j,a[1].j)!=a[1].j||
           StaticLongV(e,math,max,a[0].j,a[1].j)!=a[1].j||e->CallStaticLongMethodA(math,max,a)!=a[1].j)return false;
        a[0].j=-1;a[0].z=1;a[1].j=-1;a[1].z=0;
        if(e->functions->CallStaticBooleanMethod(e,boolean,logic,JNI_TRUE,JNI_FALSE)!=JNI_TRUE||
           StaticBooleanV(e,boolean,logic,JNI_TRUE,JNI_FALSE)!=JNI_TRUE||
           e->CallStaticBooleanMethodA(boolean,logic,a)!=JNI_TRUE)return false;
        a[0].f=-0.0f;
        if(static_cast<std::uint32_t>(e->CallStaticIntMethodA(floats,raw,a))!=0x80000000u||
           e->ExceptionCheck())return false;
        auto overflow=e->NewStringUTF("128");
        if(!overflow||e->CallStaticByteMethod(bytes,parse,overflow)!=0||!e->ExceptionCheck())return false;
        auto thrown=e->ExceptionOccurred();
        e->ExceptionClear();
        auto type=e->FindClass("java/lang/NumberFormatException");
        return thrown&&type&&e->IsInstanceOf(thrown,type)&&!e->ExceptionCheck();
    }();
    if(e->ExceptionCheck())e->ExceptionClear();
    e->PopLocalFrame(nullptr);
    return ok;
}
inline void StaticVoidV(JNIEnv* e,jclass c,jmethodID m,...) {
    va_list l;va_start(l,m);e->CallStaticVoidMethodV(c,m,l);va_end(l);
}
inline bool UseStaticVoid(JNIEnv* e) {
    if(e->PushLocalFrame(16)!=JNI_OK)return false;
    char original[16]{};
    if(prctl(PR_GET_NAME,original,0,0,0)!=0){e->PopLocalFrame(nullptr);return false;}
    const bool ok=[&](){
        auto thread=e->FindClass("com/ea/EAThread/EAThread");
        auto process=e->FindClass("android/os/Process");
        auto writer=e->FindClass("com/king/core/UncaughtExceptionWriter");
        auto adjust=e->FindClass("com/adjust/sdk/Adjust");
        auto absent=e->FindClass("java/lang/UnsupportedOperationException");
        if(!thread||!process||!writer||!adjust||!absent)return false;
        auto name=e->GetStaticMethodID(thread,"setCurrentThreadName","(Ljava/lang/String;)V");
        auto priority=e->GetStaticMethodID(process,"setThreadPriority","(I)V");
        auto enable=e->GetStaticMethodID(writer,"enable","()V");
        auto adid=e->GetStaticMethodID(adjust,"getAdid","(Lcom/adjust/sdk/OnAdidReadListener;)V");
        auto first=e->NewStringUTF("armr-direct"),second=e->NewStringUTF("armr-vector"),third=e->NewStringUTF("armr-array");
        if(!name||!priority||!enable||!adid||!first||!second||!third||e->ExceptionCheck())return false;
        const auto current_name=[&](const char* expected){
            char read[16]{};
            return !e->ExceptionCheck()&&prctl(PR_GET_NAME,read,0,0,0)==0&&std::strcmp(read,expected)==0;
        };
        e->functions->CallStaticVoidMethod(e,thread,name,first);
        if(!current_name("armr-direct"))return false;
        StaticVoidV(e,thread,name,second);
        if(!current_name("armr-vector"))return false;
        jvalue a{};a.l=third;e->CallStaticVoidMethodA(thread,name,&a);
        if(!current_name("armr-array"))return false;
        errno=0;const int nice=getpriority(PRIO_PROCESS,0);
        if(errno!=0||nice< -20||nice>19)return false;
        // Actual current guest thread's existing priority, not a fabricated
        // boost or arbitrary host process operation.
        a.i=nice;e->CallStaticVoidMethodA(process,priority,&a);
        if(e->ExceptionCheck()||getpriority(PRIO_PROCESS,0)!=nice)return false;
        const auto unavailable=[&](){
            if(!e->ExceptionCheck())return false;
            auto ex=e->ExceptionOccurred();e->ExceptionClear();
            return ex&&e->IsInstanceOf(ex,absent)&&!e->ExceptionCheck();
        };
        e->CallStaticVoidMethodA(writer,enable,nullptr);
        if(!unavailable())return false;
        a.l=nullptr;e->CallStaticVoidMethodA(adjust,adid,&a);
        return unavailable(); // no fake Adjust advertising ID callback
    }();
    if(e->ExceptionCheck())e->ExceptionClear();
    const bool restored=prctl(PR_SET_NAME,original,0,0,0)==0;
    e->PopLocalFrame(nullptr);
    return ok&&restored;
}
inline bool UseStaticClocks(JNIEnv* e) {
    if(e->PushLocalFrame(8)!=JNI_OK)return false;
    const bool ok=[&](){
        auto system=e->FindClass("java/lang/System"), android=e->FindClass("android/os/SystemClock");
        if(!system||!android)return false;
        auto nano=e->GetStaticMethodID(system,"nanoTime","()J");
        auto wall=e->GetStaticMethodID(system,"currentTimeMillis","()J");
        auto cpu=e->GetStaticMethodID(android,"currentThreadTimeMillis","()J");
        auto elapsed=e->GetStaticMethodID(android,"elapsedRealtimeNanos","()J");
        auto uptime=e->GetStaticMethodID(android,"uptimeMillis","()J");
        if(!nano||!wall||!cpu||!elapsed||!uptime||e->ExceptionCheck())return false;
        const auto wall_ms=e->CallStaticLongMethodA(system,wall,nullptr);
        const auto before=StaticLongV(e,system,nano);
        const auto before_cpu=e->CallStaticLongMethodA(android,cpu,nullptr);
        const auto boot=e->CallStaticLongMethod(android,elapsed);
        const auto up=e->CallStaticLongMethod(android,uptime);
        timespec delay{0,100000000};
        if(nanosleep(&delay,nullptr)!=0)return false;
        const auto after=e->functions->CallStaticLongMethod(e,system,nano);
        const auto after_cpu=StaticLongV(e,android,cpu);
        const auto wall_delta=after-before, cpu_delta=after_cpu-before_cpu;
        __android_log_print(ANDROID_LOG_INFO,"armrtest","STATIC-CLOCK wall_ns=%lld cpu_ms=%lld",
            static_cast<long long>(wall_delta),static_cast<long long>(cpu_delta));
        // Wait really advances wall time, not thread CPU accounting.
        return !e->ExceptionCheck()&&wall_ms>1700000000000LL&&boot>=up*1000000-10000000&&
            up>=0&&before_cpu>=0&&cpu_delta>=0&&wall_delta>=90000000&&cpu_delta+30<wall_delta/1000000;
    }();
    if(e->ExceptionCheck())e->ExceptionClear();
    e->PopLocalFrame(nullptr);
    return ok;
}
}
