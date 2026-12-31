#pragma once
#include <jni.h>
#include <android/log.h>
#include <array>
#include <cstdint>
#include <chrono>
#include <thread>
#include <cstdlib>
#include <string>
#include <limits>

namespace armr_testgame {
// Ask through the actual Context and Java service with an independent 32 kHz
// source. Its sample rate is not necessarily the primary output rate.
inline void CheckOutputProperties(JNIEnv* env,jobject context,void(*check)(const char*,bool)) {
    if (env->PushLocalFrame(24)!=JNI_OK) {check("jni-audio-output-property-frame",false);return;}
    const auto cx=env->FindClass("android/content/Context"), am=env->FindClass("android/media/AudioManager");
    const auto trackClass=env->FindClass("android/media/AudioTrack");
    const auto service=env->GetMethodID(cx,"getSystemService","(Ljava/lang/String;)Ljava/lang/Object;");
    const auto query=env->GetMethodID(am,"getProperty","(Ljava/lang/String;)Ljava/lang/String;");
    auto manager=env->CallObjectMethod(context,service,env->NewStringUTF("audio"));
    const auto min=env->GetStaticMethodID(trackClass,"getMinBufferSize","(III)I");
    const auto size=env->CallStaticIntMethod(trackClass,min,32000,12,2);
    const auto ctor=env->GetMethodID(trackClass,"<init>","(IIIIII)V");
    auto track=env->NewObject(trackClass,ctor,3,32000,12,2,size,1);
    const auto state=env->GetMethodID(trackClass,"getState","()I");
    const bool open=track && env->CallIntMethod(track,state)==1;
    const auto rate_key=env->NewStringUTF("android.media.property.OUTPUT_SAMPLE_RATE");
    const auto period_key=env->NewStringUTF("android.media.property.OUTPUT_FRAMES_PER_BUFFER");
    const auto unknown=env->NewStringUTF("dev.armr.UNKNOWN_OUTPUT_PROPERTY");
    const auto decimal=[&](jstring key)->int {
        auto value=static_cast<jstring>(env->CallObjectMethod(manager,query,key));
        if(!value) return 0;
        const auto p=env->GetStringUTFChars(value,nullptr);
        int n=0;
        if(!p) n=-1;
        else {
            for(const char* c=p;*c;++c){if(*c<'0'||*c>'9'||n>1000000){n=-1;break;}n=n*10+*c-'0';}
            env->ReleaseStringUTFChars(value,p);
        }
        env->DeleteLocalRef(value);
        return n;
    };
    const int rate=decimal(rate_key);int frames=decimal(period_key);
    for(int i=0;open&&frames==0&&i<20;++i){
        std::this_thread::sleep_for(std::chrono::milliseconds(5));frames=decimal(period_key);
    }
    const int other=decimal(unknown);
    const auto routes=env->GetMethodID(am,"getDevices","(I)[Landroid/media/AudioDeviceInfo;");
    const auto devClass=env->FindClass("android/media/AudioDeviceInfo");
    const auto getType=env->GetMethodID(devClass,"getType","()I");
    const auto sink=env->GetMethodID(devClass,"isSink","()Z"); const auto source=env->GetMethodID(devClass,"isSource","()Z");
    const auto inputs=static_cast<jobjectArray>(env->CallObjectMethod(manager,routes,1));
    const auto outputs=static_cast<jobjectArray>(env->CallObjectMethod(manager,routes,2));
    const auto both=static_cast<jobjectArray>(env->CallObjectMethod(manager,routes,3));
    const auto data=outputs?env->GetArrayLength(outputs):-1;
    const auto all=both?env->GetArrayLength(both):-1;
    check("jni-real-audio-devices-direction",inputs&&env->GetArrayLength(inputs)==0&&outputs&&both&&data==(rate>0?1:0)&&all==data&&!env->ExceptionCheck());
    bool snapshot=!open && data==0;
    if(open && data==1) {
        const auto first=env->GetObjectArrayElement(outputs,0);
        auto retained=env->NewGlobalRef(first); env->DeleteLocalRef(first); env->DeleteLocalRef(outputs); env->DeleteLocalRef(both);
        const bool direction=retained&&env->CallBooleanMethod(retained,sink)&&!env->CallBooleanMethod(retained,source);
        const bool unknownType=retained&&env->CallIntMethod(retained,getType)==0;
        auto rates=static_cast<jintArray>(env->CallObjectMethod(retained,env->GetMethodID(devClass,"getSampleRates","()[I")));
        jint sampled=0; if(rates&&env->GetArrayLength(rates)==1)env->GetIntArrayRegion(rates,0,1,&sampled);
        snapshot=direction && unknownType && rates && sampled==rate && rate>0 && !env->ExceptionCheck();
        if(retained)env->DeleteGlobalRef(retained);
    }
    check("jni-real-audio-device-snapshot",snapshot&&!env->ExceptionCheck());
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_AUDIO_ENDPOINTS output=%d all=%d expected_rate=%d active=%d snapshot=%d",data,all,rate,open?1:0,snapshot?1:0);
    check("jni-audio-manager-output-profile",manager && !env->ExceptionCheck() && other==0 &&
        (open ? rate>0 && frames>=0 : rate==0 && frames==0));
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_MIXER_PROPERTIES device=%d source_rate=32000 output_rate=%d period=%d unknown=%d",open?1:0,rate,frames,other);
    if(track)env->CallVoidMethod(track,env->GetMethodID(trackClass,"release","()V"));
    env->PopLocalFrame(nullptr);
}
inline void CheckJavaAudioTrack(JNIEnv* env,void(*check)(const char*,bool)) {
    const jclass cls=env->FindClass("android/media/AudioTrack");
    const auto min=env->GetStaticMethodID(cls,"getMinBufferSize","(III)I");
    jvalue minArgs[3]{};minArgs[0].i=44100;minArgs[1].i=12;minArgs[2].i=2;
    const jint size=env->CallStaticIntMethodA(cls,min,minArgs);
    const bool formats=size>=256*4&&size%4==0&&
        env->CallStaticIntMethod(cls,min,1,12,2)==-2;
    check("jni-audiotrack-format-minimum",formats&&!env->ExceptionCheck());
    if(!formats)return;
    const auto ctor=env->GetMethodID(cls,"<init>","(IIIIII)V");
    const auto state=env->GetMethodID(cls,"getState","()I");
    const auto playState=env->GetMethodID(cls,"getPlayState","()I");
    const auto rate=env->GetMethodID(cls,"getSampleRate","()I");
    const auto channels=env->GetMethodID(cls,"getChannelCount","()I");
    const auto frames=env->GetMethodID(cls,"getBufferSizeInFrames","()I");
    const auto head=env->GetMethodID(cls,"getPlaybackHeadPosition","()I");
    const auto play=env->GetMethodID(cls,"play","()V");
    const auto pause=env->GetMethodID(cls,"pause","()V");
    const auto flush=env->GetMethodID(cls,"flush","()V");
    const auto stop=env->GetMethodID(cls,"stop","()V");
    const auto release=env->GetMethodID(cls,"release","()V");
    const auto writeShort=env->GetMethodID(cls,"write","([SII)I");
    const auto writeByte=env->GetMethodID(cls,"write","([BIII)I");
    const auto volume=env->GetMethodID(cls,"setVolume","(F)I");
    const auto isException=[&](const char* type){
        jthrowable thrown=env->ExceptionOccurred();env->ExceptionClear();
        jclass ec=env->FindClass(type);
        bool yes=thrown&&ec&&env->IsInstanceOf(thrown,ec);
        if(thrown)env->DeleteLocalRef(thrown);
        if(ec)env->DeleteLocalRef(ec);
        return yes;
    };
    jobject bad=env->NewObject(cls,ctor,3,1,12,2,size,1);
    check("jni-audiotrack-invalid-constructor",!bad&&isException("java/lang/IllegalArgumentException"));
    jvalue args[6]{};args[0].i=3;args[1].i=44100;args[2].i=12;args[3].i=2;args[4].i=size;args[5].i=1;
    jobject local=env->NewObjectA(cls,ctor,args);
    if(!local){check("jni-audiotrack-create",false);return;}
    jobject track=env->NewGlobalRef(local);env->DeleteLocalRef(local);
    jshortArray shortArray=env->NewShortArray(516);std::array<jshort,516> samples{};
    samples[0]=5700;samples[1]=-5800;samples[514]=5900;samples[515]=-6000;
    for(unsigned i=2;i<514;i+=2){samples[i]=-12288;samples[i+1]=20480;}
    env->SetShortArrayRegion(shortArray,0,samples.size(),samples.data());
    if(env->CallIntMethod(track,state)==0){
        env->CallVoidMethod(track,play);
        check("jni-audiotrack-device-unavailable",isException("java/lang/IllegalStateException")&&
            env->CallIntMethod(track,writeShort,shortArray,2,512)==-3);
        env->CallVoidMethod(track,release);
        env->DeleteGlobalRef(track);env->DeleteLocalRef(shortArray);env->DeleteLocalRef(cls);
        __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_JAVA_AUDIO_TRACK device=unavailable");
        return;
    }
    check("jni-audiotrack-initialized-alias",env->CallIntMethod(track,state)==1&&
        env->CallIntMethod(track,playState)==1&&env->CallIntMethod(track,rate)==44100&&
        env->CallIntMethod(track,channels)==2&&env->CallIntMethod(track,frames)>=size/4);
    check("jni-audiotrack-bad-array-range",env->CallIntMethod(track,writeShort,shortArray,510,20)==-2&&
        env->CallIntMethod(track,writeShort,shortArray,-1,8)==-2);
    jvalue shortArgs[3]{};shortArgs[0].l=shortArray;shortArgs[1].i=2;shortArgs[2].i=512;
    const auto first=env->CallIntMethodA(track,writeShort,shortArgs);
    check("jni-audiotrack-paused-prequeue",first==512&&env->CallIntMethod(track,head)==0);
    env->CallVoidMethodA(track,play,nullptr);
    auto await=[&](jobject receiver,jint expected){
        jint pos=0;
        for(int i=0;i<200&&pos<expected;++i){
            pos=env->CallIntMethod(receiver,head);
            if(pos<expected)std::this_thread::sleep_for(std::chrono::milliseconds(2));
        }
        return pos==expected;
    };
    check("jni-audiotrack-short-playback-head",env->CallIntMethod(track,playState)==3&&await(track,256));
    check("jni-audiotrack-volume-range",env->CallIntMethod(track,volume,1.0)==0&&
        env->CallIntMethod(track,volume,-1.0)==0 &&
        env->CallIntMethod(track,volume,1.0)==0);
    jbyteArray byteArray=env->NewByteArray(520);std::array<jbyte,520> bytes{};
    for(unsigned i=4;i<516;i+=4){bytes[i]=0;bytes[i+1]=64;bytes[i+2]=0;bytes[i+3]=-32;}
    for(unsigned i=0;i<4;++i){bytes[i]=17;bytes[i+516]=19;}
    env->SetByteArrayRegion(byteArray,0,bytes.size(),bytes.data());
    const jint second=env->CallIntMethod(track,writeByte,byteArray,4,512,1);
    check("jni-audiotrack-byte-nonblocking",second==512&&await(track,384));
    env->CallVoidMethod(track,pause);
    const bool paused=env->CallIntMethod(track,playState)==2;
    for(unsigned i=2;i<130;i+=2){samples[i]=28672;samples[i+1]=-28672;}
    env->SetShortArrayRegion(shortArray,0,samples.size(),samples.data());
    const bool queued=env->CallIntMethod(track,writeShort,shortArray,2,128)==128;
    env->CallVoidMethod(track,flush);
    check("jni-audiotrack-paused-flush",paused&&queued&&env->CallIntMethod(track,head)==0);
    for(unsigned i=2;i<258;i+=2){samples[i]=8192;samples[i+1]=-16384;}
    env->SetShortArrayRegion(shortArray,0,samples.size(),samples.data());
    env->CallVoidMethod(track,play);
    const bool fourth=env->CallIntMethod(track,writeShort,shortArray,2,256)==256&&await(track,128);
    env->CallVoidMethod(track,stop);
    check("jni-audiotrack-real-stop",fourth&&!env->ExceptionCheck()&&env->CallIntMethod(track,playState)==1&&
        env->CallIntMethod(track,head)==0);
    // These distinctive constant PCM values are also inspected externally at
    // the actual 44.1kHz stereo output. Set gains AFTER queueing, while stopped.
    const auto stereo=env->GetMethodID(cls,"setStereoVolume","(FF)I");
    auto setStereo=[&](float l,float r) {
        jvalue vals[2]{};vals[0].f=l;vals[1].f=r;
        return env->CallIntMethodA(track,stereo,vals);
    };
    for(unsigned i=2;i<96+2;i+=2){samples[i]=15008;samples[i+1]=-20336;}
    env->SetShortArrayRegion(shortArray,0,samples.size(),samples.data());
    bool gainOK=stereo!=nullptr;
    for(int part=0;part<3;++part) {
        const bool wrote=env->CallIntMethod(track,writeShort,shortArray,2,96)==96;
        bool set=false;
        if(part==0 && stereo) {
            set=setStereo(0.375f,0.6875f)==0;
            // A bad right side must not partly apply the valid left side.
            setStereo(1.0f,std::numeric_limits<float>::quiet_NaN());
            const bool refused=isException("java/lang/IllegalArgumentException");
            check("jni-audiotrack-nan-gain-refused",refused);
            set=set&&refused;
        } else if(part==1 && stereo) {
            set=setStereo(-3.0f,2.0f)==0;  // mute left, unity right
        } else if(part==2) {
            set=env->CallIntMethod(track,volume,0.4375)==0;  // replace both previous gains
        }
        env->CallVoidMethod(track,play);
        const bool drained=await(track,48);env->CallVoidMethod(track,stop);
        gainOK=gainOK&&wrote&&set&&drained&&!env->ExceptionCheck();
    }
    check("jni-audiotrack-buffered-stereo-and-scalar-replacement",gainOK);
    env->CallVoidMethod(track,release);
    const bool released=env->CallIntMethod(track,state)==0&&env->CallIntMethod(track,writeShort,shortArray,2,8)==-3;
    env->CallVoidMethod(track,play);
    check("jni-audiotrack-released-refusal",released&&isException("java/lang/IllegalStateException"));
    env->DeleteGlobalRef(track);
    const jint monoSize=env->CallStaticIntMethod(cls,min,44100,4,2);
    jobject mono=env->NewObject(cls,ctor,3,44100,4,2,monoSize,1);
    for(unsigned i=2;i<66;++i)samples[i]=-4096;
    env->SetShortArrayRegion(shortArray,0,samples.size(),samples.data());
    bool monoOK=mono&&env->CallIntMethod(mono,state)==1&&env->CallIntMethod(mono,channels)==1;
    if(monoOK){
        env->CallVoidMethod(mono,play);
        monoOK=env->CallIntMethod(mono,writeShort,shortArray,2,64)==64&&await(mono,64);
        // Last reference cleanup, deliberately no explicit release.
        env->DeleteLocalRef(mono);
    }else if(mono)env->DeleteLocalRef(mono);
    check("jni-audiotrack-mono-last-reference",monoOK);
    env->DeleteLocalRef(shortArray);env->DeleteLocalRef(byteArray);env->DeleteLocalRef(cls);
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_JAVA_AUDIO_TRACK stereo=512 mono=64 flushed_frames=64 device=real-sink");
}
}
