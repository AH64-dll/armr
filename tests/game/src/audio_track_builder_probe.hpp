#pragma once
#include <jni.h>
#include <android/log.h>
#include <array>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <chrono>
#include <thread>

namespace armr_testgame {
inline void CheckJavaAudioBuilders(JNIEnv* env,void(*check)(const char*,bool)) {
    const auto exception=[&](const char* type){
        jthrowable thrown=env->ExceptionOccurred();env->ExceptionClear();
        jclass ec=env->FindClass(type);
        const bool yes=thrown&&ec&&env->IsInstanceOf(thrown,ec);
        if(thrown)env->DeleteLocalRef(thrown);
        if(ec)env->DeleteLocalRef(ec);
        return yes;
    };
    env->PushLocalFrame(48);
    const jclass ab=env->FindClass("android/media/AudioAttributes$Builder");
    const jclass fb=env->FindClass("android/media/AudioFormat$Builder");
    const jclass tb=env->FindClass("android/media/AudioTrack$Builder");
    const jclass ac=env->FindClass("android/media/AudioAttributes");
    const jclass fc=env->FindClass("android/media/AudioFormat");
    const jclass tc=env->FindClass("android/media/AudioTrack");
    const auto create=[&](jclass c){return env->NewObject(c,env->GetMethodID(c,"<init>","()V"));};
    const auto usage=env->GetMethodID(ab,"setUsage","(I)Landroid/media/AudioAttributes$Builder;");
    const auto content=env->GetMethodID(ab,"setContentType","(I)Landroid/media/AudioAttributes$Builder;");
    const auto createAttrs=env->GetMethodID(ab,"build","()Landroid/media/AudioAttributes;");
    const auto getUsage=env->GetMethodID(ac,"getUsage","()I");
    const auto getContent=env->GetMethodID(ac,"getContentType","()I");
    const auto setRate=env->GetMethodID(fb,"setSampleRate","(I)Landroid/media/AudioFormat$Builder;");
    const auto setEnc=env->GetMethodID(fb,"setEncoding","(I)Landroid/media/AudioFormat$Builder;");
    const auto setMask=env->GetMethodID(fb,"setChannelMask","(I)Landroid/media/AudioFormat$Builder;");
    const auto createFormat=env->GetMethodID(fb,"build","()Landroid/media/AudioFormat;");
    const auto fmtRate=env->GetMethodID(fc,"getSampleRate","()I");
    const auto fmtEnc=env->GetMethodID(fc,"getEncoding","()I");
    const auto fmtMask=env->GetMethodID(fc,"getChannelMask","()I");
    const auto fmtChannels=env->GetMethodID(fc,"getChannelCount","()I");
    const auto aBuilder=create(ab),fBuilder=create(fb),tBuilder=create(tb);
    auto fluent=[&](jobject original,jmethodID method,jint value,bool array){
        jvalue a{};a.i=value;
        jobject alias=array?env->CallObjectMethodA(original,method,&a):env->CallObjectMethod(original,method,value);
        const bool ok=alias&&env->IsSameObject(original,alias);
        if(alias)env->DeleteLocalRef(alias);
        return ok&&!env->ExceptionCheck();
    };
    const bool attrsBuilt=fluent(aBuilder,usage,14,true)&&fluent(aBuilder,content,2,false);
    jobject attrs=env->CallObjectMethod(aBuilder,createAttrs);
    const bool changedUsage=fluent(aBuilder,usage,1,false);
    check("jni-audio-attributes-builder-snapshot",attrsBuilt&&changedUsage&&attrs&&
        env->CallIntMethod(attrs,getUsage)==14&&env->CallIntMethod(attrs,getContent)==2);
    jobject invalid=env->CallObjectMethod(fBuilder,setEnc,99);
    check("jni-audio-format-builder-rejection",!invalid&&exception("java/lang/IllegalArgumentException"));
    const bool formatBuilt=fluent(fBuilder,setRate,44100,false)&&fluent(fBuilder,setEnc,2,true)&&fluent(fBuilder,setMask,12,false);
    jobject format=env->CallObjectMethodA(fBuilder,createFormat,nullptr);
    const bool changedRate=fluent(fBuilder,setRate,22050,true);
    check("jni-audio-format-builder-snapshot",formatBuilt&&changedRate&&format&&env->CallIntMethod(format,fmtRate)==44100&&
        env->CallIntMethod(format,fmtEnc)==2&&env->CallIntMethod(format,fmtMask)==12&&env->CallIntMethod(format,fmtChannels)==2);
    const auto putAttrs=env->GetMethodID(tb,"setAudioAttributes","(Landroid/media/AudioAttributes;)Landroid/media/AudioTrack$Builder;");
    const auto putFormat=env->GetMethodID(tb,"setAudioFormat","(Landroid/media/AudioFormat;)Landroid/media/AudioTrack$Builder;");
    const auto putBytes=env->GetMethodID(tb,"setBufferSizeInBytes","(I)Landroid/media/AudioTrack$Builder;");
    const auto putMode=env->GetMethodID(tb,"setTransferMode","(I)Landroid/media/AudioTrack$Builder;");
    const auto build=env->GetMethodID(tb,"build","()Landroid/media/AudioTrack;");
    jobject alias=env->CallObjectMethod(tBuilder,putAttrs,attrs);
    const bool aOk=alias&&env->IsSameObject(alias,tBuilder);if(alias)env->DeleteLocalRef(alias);
    jvalue fmtArg{};fmtArg.l=format;
    alias=env->CallObjectMethodA(tBuilder,putFormat,&fmtArg);
    const bool fOk=alias&&env->IsSameObject(alias,tBuilder);if(alias)env->DeleteLocalRef(alias);
    const bool stream=aOk&&fOk&&fluent(tBuilder,putBytes,4096,true)&&fluent(tBuilder,putMode,1,false);
    // Both immutable source objects and both mutable source builders can be
    // discarded before building the actual track; the track builder owns snapshots.
    env->DeleteLocalRef(attrs);env->DeleteLocalRef(format);
    env->DeleteLocalRef(aBuilder);env->DeleteLocalRef(fBuilder);
    jobject track=env->CallObjectMethodA(tBuilder,build,nullptr);
    if(!track){
        check("jni-audiotrack-builder-device-unavailable",stream&&exception("java/lang/UnsupportedOperationException"));
        env->PopLocalFrame(nullptr);return;
    }
    const auto state=env->GetMethodID(tc,"getState","()I");
    const auto getAttrs=env->GetMethodID(tc,"getAudioAttributes","()Landroid/media/AudioAttributes;");
    const auto getFmt=env->GetMethodID(tc,"getFormat","()Landroid/media/AudioFormat;");
    const auto play=env->GetMethodID(tc,"play","()V");
    const auto stop=env->GetMethodID(tc,"stop","()V");
    const auto release=env->GetMethodID(tc,"release","()V");
    const auto head=env->GetMethodID(tc,"getPlaybackHeadPosition","()I");
    const auto write=env->GetMethodID(tc,"write","(Ljava/nio/ByteBuffer;II)I");
    jobject actualAttrs=env->CallObjectMethod(track,getAttrs),actualFmt=env->CallObjectMethod(track,getFmt);
    check("jni-audiotrack-builder-real-source",stream&&env->CallIntMethod(track,state)==1&&
        actualAttrs&&env->CallIntMethod(actualAttrs,getUsage)==14&&env->CallIntMethod(actualAttrs,getContent)==2&&
        actualFmt&&env->CallIntMethod(actualFmt,fmtRate)==44100&&env->CallIntMethod(actualFmt,fmtChannels)==2);
    constexpr int capacity=780;
    auto* storage=static_cast<uint8_t*>(std::malloc(capacity));
    if(!storage){check("jni-audiotrack-direct-buffer",false);env->CallVoidMethod(track,release);env->PopLocalFrame(nullptr);return;}
    std::memset(storage,0x7b,capacity);
    for(unsigned i=4;i<772;i+=4){const int16_t pair[]={4096,28672};std::memcpy(storage+i,pair,4);}
    const jclass bc=env->FindClass("java/nio/Buffer");
    const auto position=env->GetMethodID(bc,"position","(I)Ljava/nio/Buffer;");
    const auto limit=env->GetMethodID(bc,"limit","(I)Ljava/nio/Buffer;");
    const auto pos=env->GetMethodID(bc,"position","()I");
    jobject b=env->NewDirectByteBuffer(storage,capacity);
    alias=env->CallObjectMethod(b,limit,772);if(alias)env->DeleteLocalRef(alias);
    alias=env->CallObjectMethod(b,position,4);if(alias)env->DeleteLocalRef(alias);
    const bool bounds=env->CallIntMethod(track,write,b,769,1)==-2&&env->CallIntMethod(b,pos)==4;
    env->CallVoidMethod(track,play);
    auto await=[&](jint expected){
        jint n=0;for(int i=0;i<200&&n<expected;++i){n=env->CallIntMethod(track,head);
            if(n<expected)std::this_thread::sleep_for(std::chrono::milliseconds(2));}
        return n==expected;
    };
    const jint first=env->CallIntMethod(track,write,b,768,1);
    const bool firstOk=bounds&&first==768&&env->CallIntMethod(b,pos)==772&&await(192)&&storage[0]==0x7b&&storage[776]==0x7b;
    check("jni-audiotrack-direct-buffer",firstOk);
    // Same buffer identity retains position through a real global alias.
    jobject global=env->NewGlobalRef(b);env->DeleteLocalRef(b);
    alias=env->CallObjectMethod(global,position,4);if(alias)env->DeleteLocalRef(alias);
    alias=env->CallObjectMethod(global,limit,260);if(alias)env->DeleteLocalRef(alias);
    for(unsigned i=4;i<260;i+=4){const int16_t pair[]={24576,-4096};std::memcpy(storage+i,pair,4);}
    jvalue writeArgs[3]{};writeArgs[0].l=global;writeArgs[1].i=256;writeArgs[2].i=0;
    const jint second=env->CallIntMethodA(track,write,writeArgs);
    check("jni-audiotrack-direct-buffer-alias",second==256&&env->CallIntMethod(global,pos)==260&&await(256));
    alias=env->CallObjectMethod(global,position,4);if(alias)env->DeleteLocalRef(alias);
    std::free(storage);
    check("jni-audiotrack-direct-stale-storage",env->CallIntMethod(track,write,global,4,1)==-2&&
        env->GetDirectBufferAddress(global)==nullptr&&!env->ExceptionCheck());
    env->DeleteGlobalRef(global);
    // Each marker is deliberately off the PCM16 grid. The capture oracle
    // checks the actual float device stream, not only Java return values.
    env->PushLocalFrame(32);
    const auto fw=env->GetMethodID(tc,"write","([FIII)I");
    const auto iw=env->GetMethodID(tc,"write","([SIII)I");
    const auto encoding=env->GetMethodID(tc,"getAudioFormat","()I");
    const auto minBytes=env->GetStaticMethodID(tc,"getMinBufferSize","(III)I");
    auto probeFormats=create(fb);
    const bool fReady=fluent(probeFormats,setRate,44100,false)&&fluent(probeFormats,setMask,12,false)&&fluent(probeFormats,setEnc,4,true);
    jobject fpFormat=env->CallObjectMethod(probeFormats,createFormat);
    auto trackBuild=create(tb);
    auto fpAlias=env->CallObjectMethod(trackBuild,putFormat,fpFormat);
    if(fpAlias)env->DeleteLocalRef(fpAlias);
    jobject ft=env->CallObjectMethod(trackBuild,build);
    const bool real=fReady&&ft&&fpFormat&&!env->ExceptionCheck()&&env->CallIntMethod(ft,state)==1;
    check("jni-audiotrack-float-source",real);
    if(real){
        jobject seen=env->CallObjectMethod(ft,getFmt);
        check("jni-audiotrack-float-format",seen&&env->CallIntMethod(seen,fmtEnc)==4&&env->CallIntMethod(ft,encoding)==4&&
            env->CallStaticIntMethod(tc,minBytes,44100,12,4)==2*env->CallStaticIntMethod(tc,minBytes,44100,12,2));
        std::array<jfloat,266> marker{};marker.fill(0.94f);
        for(int i=2;i<258;i+=2){marker[i]=0.123456791f;marker[i+1]=-0.333333343f;}
        jfloatArray fa=env->NewFloatArray(static_cast<jsize>(marker.size()));
        env->SetFloatArrayRegion(fa,0,static_cast<jsize>(marker.size()),marker.data());
        jshortArray sa=env->NewShortArray(2);
        check("jni-audiotrack-float-rejects-wrong-array",env->CallIntMethod(ft,iw,sa,0,2,1)==-3&&env->CallIntMethod(track,fw,fa,0,2,1)==-3);
        check("jni-audiotrack-float-range",env->CallIntMethod(ft,fw,fa,2,265,1)==-2&&env->CallIntMethod(ft,fw,fa,2,256,2)==-2&&env->CallIntMethod(ft,fw,fa,2,1,1)==0);
        env->CallVoidMethod(ft,play);
        jvalue args[4]{};args[0].l=fa;args[1].i=2;args[2].i=256;args[3].i=0;
        auto drained=[&](int expected){
            for(int i=0;i<200;i++){int n=env->CallIntMethod(ft,head);if(n>=expected)return n==expected;
               std::this_thread::sleep_for(std::chrono::milliseconds(2));}
            return false;
        };
        check("jni-audiotrack-float-array",env->CallIntMethodA(ft,fw,args)==256&&drained(128));
        auto* raw=static_cast<float*>(std::malloc(sizeof(float)*132));
        bool buffered=false;
        if(raw){
            std::fill_n(raw,132,0.94f);
            for(int i=2;i<130;i+=2){raw[i]=-0.745678902f;raw[i+1]=0.234567895f;}
            jobject view=env->NewDirectByteBuffer(raw,132*sizeof(float));
            auto alias2=env->CallObjectMethod(view,position,8);
            if(alias2)env->DeleteLocalRef(alias2);
            auto alias3=env->CallObjectMethod(view,limit,520);
            if(alias3)env->DeleteLocalRef(alias3);
            buffered=env->CallIntMethod(ft,write,view,512,1)==512&&env->CallIntMethod(view,pos)==520&&drained(192);
            env->DeleteLocalRef(view);std::free(raw);
        }
        check("jni-audiotrack-float-direct-buffer",buffered);
        env->CallVoidMethod(ft,stop);env->CallVoidMethod(ft,release);
        check("jni-audiotrack-float-released",env->CallIntMethod(ft,fw,fa,2,2,1)==-3&&!env->ExceptionCheck());
    } else if(env->ExceptionCheck()){env->ExceptionClear();}
    env->PopLocalFrame(nullptr);
    env->CallVoidMethod(track,stop);env->CallVoidMethod(track,release);
    check("jni-audiotrack-builder-release",!env->ExceptionCheck()&&env->CallIntMethod(track,state)==0);
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_JAVA_AUDIO_BUILDER direct=256 PCM16 frames snapshots=owned");
    env->PopLocalFrame(nullptr);
}
}
