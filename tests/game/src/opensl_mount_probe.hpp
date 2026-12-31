#pragma once
#include <SLES/OpenSLES.h>
#include <SLES/OpenSLES_Android.h>
#include <chrono>
#include <fcntl.h>
#include <thread>
#include <unistd.h>

namespace armr_testgame {
// The APK supplies all three legally authored audio markers. No OS paths,
// network media, microphone, or user audio are touched.
inline void CheckOpenSlMounted(SLEngineItf engine, SLDataSink& sink,
                               void(*check)(const char*,bool)) {
    auto attempt=[&](const char* path, bool by_fd, const char* mime, SLuint32 container,
                     int expected_ms, bool play_to_end) -> SLresult {
        int fd = by_fd ? open(path,O_RDONLY) : -1;
        if(by_fd && fd<0) return SL_RESULT_IO_ERROR;
        SLDataLocator_AndroidFD bounded={SL_DATALOCATOR_ANDROIDFD,fd,0,SL_DATALOCATOR_ANDROIDFD_USE_FILE_SIZE};
        SLDataLocator_URI uri={SL_DATALOCATOR_URI,reinterpret_cast<SLchar*>(const_cast<char*>(path))};
        SLDataFormat_MIME format={SL_DATAFORMAT_MIME,
            reinterpret_cast<SLchar*>(const_cast<char*>(mime)),container};
        SLDataSource source={by_fd?static_cast<void*>(&bounded):static_cast<void*>(&uri),&format};
        SLObjectItf object=nullptr;
        SLresult status=(*engine)->CreateAudioPlayer(engine,&object,&source,&sink,0,nullptr,nullptr);
        if(fd>=0)close(fd); // decoder must already have retained the bounded file
        if(status!=SL_RESULT_SUCCESS)return object?SL_RESULT_INTERNAL_ERROR:status;
        SLPlayItf play=nullptr;SLmillisecond total=0;
        bool ok=object&&(*object)->Realize(object,SL_BOOLEAN_FALSE)==SL_RESULT_SUCCESS&&
            (*object)->GetInterface(object,SL_IID_PLAY,&play)==SL_RESULT_SUCCESS&&
            (*play)->GetDuration(play,&total)==SL_RESULT_SUCCESS&&
            (expected_ms<0?(total>=190&&total<=260):(total==SLmillisecond(expected_ms)));
        if(ok&&play_to_end) {
            ok=(*play)->SetPlayState(play,SL_PLAYSTATE_PLAYING)==SL_RESULT_SUCCESS;
            SLuint32 state=SL_PLAYSTATE_PLAYING;
            auto until=std::chrono::steady_clock::now()+std::chrono::seconds(2);
            while(ok && state==SL_PLAYSTATE_PLAYING && std::chrono::steady_clock::now()<until) {
                std::this_thread::sleep_for(std::chrono::milliseconds(2));
                ok=(*play)->GetPlayState(play,&state)==SL_RESULT_SUCCESS;
            }
            SLmillisecond pos=0;
            ok=ok&&state==SL_PLAYSTATE_PAUSED&&(*play)->GetPosition(play,&pos)==SL_RESULT_SUCCESS&&pos==total;
        }
        if(object)(*object)->Destroy(object);
        return ok?SL_RESULT_SUCCESS:SL_RESULT_INTERNAL_ERROR;
    };
    const char* wav="file:///app/assets/catalog/sub/descriptor.wav";
    const char* ogg="file:///app/assets/catalog/sub/marker.ogg";
    auto baseline=attempt(wav,false,"audio/wav",SL_CONTAINERTYPE_WAV,20,false);
    // Disabled audio returns a real no-device error only after a valid source
    // was accepted. Never let a broken parser masquerade as absent hardware.
    const bool off=baseline==SL_RESULT_RESOURCE_LOST;
    check("opensl-mounted-lowercase-control",off||baseline==SL_RESULT_SUCCESS);
    auto valid=off?SL_RESULT_RESOURCE_LOST:SL_RESULT_SUCCESS;
    check("opensl-mounted-wav-case-and-drain",
         attempt(wav,false,"AuDiO/X-WaV",SL_CONTAINERTYPE_WAV,20,true)==valid);
    check("opensl-mounted-ogg-case-and-drain",
         attempt(ogg,false,"Application/OGG",SL_CONTAINERTYPE_OGG,-1,true)==valid);
    check("opensl-mounted-mp3-fd-case-close-and-drain",
         attempt("/app/assets/catalog/sub/marker.mp3",true,"AuDiO/MpEg",SL_CONTAINERTYPE_MP3,-1,true)==valid);
    check("opensl-mounted-unspecified-sniff",attempt(wav,false,nullptr,SL_CONTAINERTYPE_UNSPECIFIED,20,false)==valid);
    check("opensl-mounted-container-contradiction",
         attempt(ogg,false,"audio/ogg",SL_CONTAINERTYPE_WAV,-1,false)==SL_RESULT_CONTENT_UNSUPPORTED);
    check("opensl-mounted-bytes-contradiction",
         attempt(wav,false,"audio/ogg",SL_CONTAINERTYPE_UNSPECIFIED,20,false)==SL_RESULT_CONTENT_UNSUPPORTED);
    check("opensl-mounted-unsupported-codec-parameter",
         attempt(ogg,false,"audio/ogg;codecs=opus",SL_CONTAINERTYPE_OGG,-1,false)==SL_RESULT_CONTENT_UNSUPPORTED);
}
}
