#pragma once
#include <jni.h>
#include <android/log.h>
#include <array>
#include <chrono>
#include <cstdio>
#include <cstdint>
#include <thread>
namespace armr_testgame {
inline void CheckJavaMediaPlayer(JNIEnv* e, void(*check)(const char*,bool)) {
    // A 20ms, mono PCM format/transport marker written by this native app.
    // Its two different halves let a capture distinguish a real seek from
    // a position counter that moves without repositioning the audio.
    constexpr int frames=882;
    std::array<unsigned char,44+2*frames> pcm{};
    auto tag=[&](size_t at,const char* v){for(unsigned j=0;j<4;j++)pcm[at+j]=v[j];};
    auto u16=[&](size_t at,unsigned v){pcm[at]=v&255;pcm[at+1]=(v>>8)&255;};
    auto u32=[&](size_t at,unsigned v){u16(at,v&65535);u16(at+2,v>>16);};
    tag(0,"RIFF");u32(4,pcm.size()-8);tag(8,"WAVE");tag(12,"fmt ");u32(16,16);u16(20,1);u16(22,1);
    u32(24,44100);u32(28,88200);u16(32,2);u16(34,16);tag(36,"data");u32(40,2*frames);
    for(int i=0;i<frames;i++)u16(44+2*i,i<441?6144:14336);
    const char* path="/data/media cue.wav";FILE* output=fopen(path,"wb");
    bool wrote=false;if(output){wrote=fwrite(pcm.data(),1,pcm.size(),output)==pcm.size();wrote=fclose(output)==0 && wrote;}
    check("jni-media-owned-mounted-wave",wrote);if(!wrote)return;
    jclass cl=e->FindClass("android/media/MediaPlayer");if(!cl){check("jni-media-class",false);return;}
    auto mk=e->GetMethodID(cl,"<init>","()V");jobject local=e->NewObject(cl,mk);
    if(!local){check("jni-media-new",false);return;}
    jobject p=e->NewGlobalRef(local);e->DeleteLocalRef(local);
    auto method=[&](const char*n,const char*d){return e->GetMethodID(cl,n,d);};
    auto source=method("setDataSource","(Ljava/lang/String;)V"),prepare=method("prepare","()V"),start=method("start","()V");
    auto pause=method("pause","()V"),stop=method("stop","()V"),reset=method("reset","()V"),release=method("release","()V");
    auto duration=method("getDuration","()I"),position=method("getCurrentPosition","()I"),playing=method("isPlaying","()Z");
    auto seek=method("seekTo","(I)V"),setloop=method("setLooping","(Z)V"),loop=method("isLooping","()Z");
    auto exception=[&](const char*t){
        auto x=e->ExceptionOccurred();e->ExceptionClear();auto typ=e->FindClass(t);
        bool ok=x&&typ&&e->IsInstanceOf(x,typ);if(x)e->DeleteLocalRef(x);if(typ)e->DeleteLocalRef(typ);return ok;
    };
    auto set=[&](const char*v){auto s=e->NewStringUTF(v);e->CallVoidMethod(p,source,s);e->DeleteLocalRef(s);};
    e->CallVoidMethod(p,start);check("jni-media-idle-not-started",exception("java/lang/IllegalStateException"));
    set("https://invalid.invalid/sample");bool denied=exception("java/io/IOException");
    set("file:///data/../outside");check("jni-media-no-network-or-traversal",denied&&exception("java/io/IOException"));
    set(path);e->CallVoidMethodA(p,prepare,nullptr);
    if(e->ExceptionCheck()){
        bool unavailable=exception("java/io/IOException");jclass tr=e->FindClass("android/media/AudioTrack");
        auto ct=e->GetMethodID(tr,"<init>","(IIIIII)V");auto st=e->GetMethodID(tr,"getState","()I");
        auto t=e->NewObject(tr,ct,3,44100,12,2,32768,1);bool off=t&&e->CallIntMethod(t,st)==0;
        check("jni-media-device-unavailable",unavailable&&off);if(t)e->DeleteLocalRef(t);e->DeleteLocalRef(tr);
        e->CallVoidMethod(p,release);e->DeleteGlobalRef(p);e->DeleteLocalRef(cl);return;
    }
    check("jni-media-prepared",e->CallIntMethod(p,duration)==20&&!e->CallBooleanMethod(p,playing));
    e->CallVoidMethod(p,seek,10);check("jni-media-seek",e->CallIntMethod(p,position)==10);
    e->CallVoidMethod(p,start);auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(2);
    while(e->CallBooleanMethod(p,playing)&&std::chrono::steady_clock::now()<deadline)std::this_thread::sleep_for(std::chrono::milliseconds(2));
    check("jni-media-natural-drain",!e->CallBooleanMethod(p,playing)&&e->CallIntMethod(p,position)==20);
    __android_log_print(ANDROID_LOG_INFO,"armrtest","ARMR_MEDIA_REACHED_DRAIN expected_seek_frames=441");
    e->CallVoidMethod(p,setloop,JNI_TRUE);e->CallVoidMethod(p,start);
    std::this_thread::sleep_for(std::chrono::milliseconds(80));
    bool looping=e->CallBooleanMethod(p,loop)&&e->CallBooleanMethod(p,playing);
    e->CallVoidMethod(p,pause);int at=e->CallIntMethod(p,position);std::this_thread::sleep_for(std::chrono::milliseconds(8));
    check("jni-media-loop-pause",looping&&!e->CallBooleanMethod(p,playing)&&at>=0&&at<=20&&e->CallIntMethod(p,position)==at);
    e->CallVoidMethod(p,stop);e->CallVoidMethod(p,start);bool rejected=exception("java/lang/IllegalStateException");
    e->CallVoidMethod(p,prepare);check("jni-media-stop-reprepare",rejected&&e->CallIntMethod(p,position)==0);
    e->CallVoidMethod(p,reset);set("file:///data/media%20cue.wav");e->CallVoidMethod(p,prepare);
    check("jni-media-reset-file-uri",!e->ExceptionCheck()&&e->CallIntMethod(p,duration)==20);
    const char* codecs[]={"/app/assets/catalog/sub/marker.mp3","/app/assets/catalog/sub/marker.ogg"};
    for(int n=0;n<2;++n){
        e->CallVoidMethod(p,reset);set(codecs[n]);e->CallVoidMethod(p,prepare);
        int total=e->CallIntMethod(p,duration);
        bool ok=!e->ExceptionCheck()&&total>=190&&total<=260;
        if(ok){
            e->CallVoidMethod(p,seek,total-30);
            int seekpos=e->CallIntMethod(p,position);ok=seekpos>=total-31&&seekpos<=total-30;
            e->CallVoidMethod(p,start);auto end=std::chrono::steady_clock::now()+std::chrono::seconds(2);
            while(e->CallBooleanMethod(p,playing)&&std::chrono::steady_clock::now()<end)std::this_thread::sleep_for(std::chrono::milliseconds(2));
            ok=ok&&!e->ExceptionCheck()&&!e->CallBooleanMethod(p,playing)&&e->CallIntMethod(p,position)==total;
        }
        check(n?"jni-media-mounted-ogg-seek-drain":"jni-media-mounted-mp3-seek-drain",ok);
        if(e->ExceptionCheck())e->ExceptionClear();
    }
    // Android asset API normally requires the media to be ZIP_STORED. The
    // Java descriptor's close must not retarget the player's retained view.
    auto ac=e->FindClass("android/content/res/AssetManager");
    auto assetManager=e->NewObject(ac,e->GetMethodID(ac,"<init>","()V"));
    auto openfd=e->GetMethodID(ac,"openFd","(Ljava/lang/String;)Landroid/content/res/AssetFileDescriptor;");
    auto fdclass=e->FindClass("android/content/res/AssetFileDescriptor");
    auto getlen=e->GetMethodID(fdclass,"getLength","()J"), declared=e->GetMethodID(fdclass,"getDeclaredLength","()J");
    auto offset=e->GetMethodID(fdclass,"getStartOffset","()J"), closefd=e->GetMethodID(fdclass,"close","()V");
    auto fdsource=method("setDataSource","(Landroid/content/res/AssetFileDescriptor;)V");
    auto descriptor=[&](const char*name){auto str=e->NewStringUTF(name);auto result=e->CallObjectMethod(assetManager,openfd,str);e->DeleteLocalRef(str);return result;};
    auto miss=descriptor("catalog/compressed.txt");
    bool refused=!miss&&exception("java/io/FileNotFoundException");auto dot=descriptor("../hello.txt");
    check("jni-media-asset-fd-reject-compressed-path",refused&&!dot&&exception("java/io/FileNotFoundException"));
    auto fd=descriptor("catalog/sub/descriptor.wav");
    bool extent=fd&&e->CallLongMethod(fd,offset)==0&&e->CallLongMethod(fd,getlen)==1808&&e->CallLongMethod(fd,declared)==1808;
    check("jni-media-asset-fd-stored-extent",extent);
    e->CallVoidMethod(p,reset);e->CallVoidMethod(p,fdsource,fd);
    auto alias=e->NewGlobalRef(fd);e->DeleteLocalRef(fd);
    e->CallVoidMethod(alias,closefd);e->CallVoidMethod(alias,closefd);
    check("jni-media-asset-fd-closed-metadata",e->CallLongMethod(alias,offset)==0&&e->CallLongMethod(alias,declared)==1808);
    e->CallVoidMethod(p,prepare);
    bool held=!e->ExceptionCheck()&&e->CallIntMethod(p,duration)==20;
    if(held){
      e->CallVoidMethod(p,seek,10);e->CallVoidMethod(p,start);
      auto end=std::chrono::steady_clock::now()+std::chrono::seconds(2);
      while(e->CallBooleanMethod(p,playing)&&std::chrono::steady_clock::now()<end)std::this_thread::sleep_for(std::chrono::milliseconds(2));
      held=!e->ExceptionCheck()&&!e->CallBooleanMethod(p,playing)&&e->CallIntMethod(p,position)==20;
    }
    check("jni-media-asset-fd-close-then-play",held);
    e->CallVoidMethod(p,reset);e->CallVoidMethod(p,fdsource,alias);bool stale=exception("java/io/IOException");
    e->CallVoidMethod(p,fdsource,nullptr);
    check("jni-media-asset-fd-stale-null",stale&&exception("java/lang/IllegalArgumentException"));
    auto makefd=e->GetMethodID(fdclass,"getFileDescriptor","()Ljava/io/FileDescriptor;");
    auto fc=e->FindClass("java/io/FileDescriptor");auto valid=e->GetMethodID(fc,"valid","()Z");
    auto fds=method("setDataSource","(Ljava/io/FileDescriptor;)V");
    auto fdr=method("setDataSource","(Ljava/io/FileDescriptor;JJ)V");
    auto full=descriptor("catalog/sub/descriptor.wav");auto file=e->CallObjectMethod(full,makefd);
    auto second=e->CallObjectMethod(full,makefd);
    bool identity=file&&second&&e->IsSameObject(file,second)&&e->CallBooleanMethod(file,valid);
    e->DeleteLocalRef(file);e->DeleteLocalRef(second);
    file=e->CallObjectMethod(full,makefd);auto keep=e->NewGlobalRef(file);e->DeleteLocalRef(file);
    second=e->CallObjectMethod(full,makefd);
    check("jni-media-file-descriptor-identity",identity&&e->IsSameObject(keep,second));e->DeleteLocalRef(second);
    e->CallVoidMethod(p,fds,keep);e->CallVoidMethod(full,closefd);
    bool closed=!e->CallBooleanMethod(keep,valid);e->DeleteLocalRef(full);
    e->CallVoidMethod(p,prepare);
    check("jni-media-file-descriptor-whole",closed&&!e->ExceptionCheck()&&e->CallIntMethod(p,duration)==20);
    e->CallVoidMethod(p,reset);e->CallVoidMethod(p,fds,keep);
    check("jni-media-file-descriptor-invalid",exception("java/lang/IllegalArgumentException"));
    e->DeleteGlobalRef(keep);
    auto packed=descriptor("catalog/sub/packed-media.bin");auto pak=e->CallObjectMethod(packed,makefd);
    e->CallVoidMethod(p,fdr,pak,static_cast<jlong>(-1),static_cast<jlong>(1808));
    bool bad=exception("java/lang/IllegalArgumentException");
    e->CallVoidMethod(p,fdr,pak,static_cast<jlong>(13),static_cast<jlong>(1807));bad=exception("java/io/IOException")&&bad;
    e->CallVoidMethod(p,fdr,pak,static_cast<jlong>(0x7fffffffffffffffLL),static_cast<jlong>(1808));bad=exception("java/io/IOException")&&bad;
    check("jni-media-file-descriptor-reject-bad-extent",bad);
    jvalue extent_args[3]{};extent_args[0].l=pak;extent_args[1].j=13;extent_args[2].j=1808;
    e->CallVoidMethodA(p,fdr,extent_args);e->CallVoidMethod(packed,closefd);e->DeleteLocalRef(packed);e->DeleteLocalRef(pak);
    e->CallVoidMethod(p,prepare);bool bounded=!e->ExceptionCheck()&&e->CallIntMethod(p,duration)==20;
    if(bounded){
      e->CallVoidMethod(p,seek,10);e->CallVoidMethod(p,start);auto end=std::chrono::steady_clock::now()+std::chrono::seconds(2);
      while(e->CallBooleanMethod(p,playing)&&std::chrono::steady_clock::now()<end)std::this_thread::sleep_for(std::chrono::milliseconds(2));
      bounded=!e->ExceptionCheck()&&!e->CallBooleanMethod(p,playing)&&e->CallIntMethod(p,position)==20;
    }
    check("jni-media-file-descriptor-actual-subrange",bounded);e->DeleteLocalRef(fc);
    e->DeleteGlobalRef(alias);e->DeleteLocalRef(assetManager);e->DeleteLocalRef(ac);e->DeleteLocalRef(fdclass);
    e->CallVoidMethod(p,release);e->CallVoidMethod(p,release);e->CallVoidMethod(p,start);
    check("jni-media-release",exception("java/lang/IllegalStateException"));
    e->DeleteGlobalRef(p);e->DeleteLocalRef(cl);
}
}
