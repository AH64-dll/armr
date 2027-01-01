#include <SLES/OpenSLES.h>
#include <SLES/OpenSLES_Android.h>
#include <android/log.h>
#include <android/native_activity.h>
#include <stddef.h>
#include <unistd.h>

extern "C" void armr_signal_garden_original_onCreate(ANativeActivity*, void*, size_t);

namespace {
void need(bool ok, const char* message) {
    if (!ok) {
        __android_log_print(ANDROID_LOG_ERROR, "armr", "ARMR_PCM_EX result=fail check=%s", message);
        _exit(87);
    }
}

void probe() {
    SLObjectItf engine_object = nullptr, mix = nullptr;
    SLEngineItf engine = nullptr;
    need(slCreateEngine(&engine_object, 0, nullptr, 0, nullptr, nullptr) == SL_RESULT_SUCCESS && engine_object,
         "engine-create");
    need((*engine_object)->Realize(engine_object, SL_BOOLEAN_FALSE) == SL_RESULT_SUCCESS,
         "engine-realize");
    need((*engine_object)->GetInterface(engine_object, SL_IID_ENGINE, &engine) == SL_RESULT_SUCCESS && engine,
         "engine-interface");
    need((*engine)->CreateOutputMix(engine, &mix, 0, nullptr, nullptr) == SL_RESULT_SUCCESS && mix,
         "mix-create");
    need((*mix)->Realize(mix, SL_BOOLEAN_FALSE) == SL_RESULT_SUCCESS, "mix-realize");
    SLDataLocator_AndroidSimpleBufferQueue queue = {SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE, 2};
    SLDataLocator_OutputMix output = {SL_DATALOCATOR_OUTPUTMIX, mix};
    SLDataSink sink = {&output, nullptr};
    const SLuint32 cases[] = {0, 31};
    for (SLuint32 channels : cases) {
        // Android PCM_EX wire fields: format tag, channels, sample rate,
        // valid bits, container, mask, endian, signed representation.
        SLuint32 pcm[8] = {4, channels, SL_SAMPLINGRATE_44_1,
            SL_PCMSAMPLEFORMAT_FIXED_16, SL_PCMSAMPLEFORMAT_FIXED_16,
            SL_SPEAKER_FRONT_LEFT | SL_SPEAKER_FRONT_RIGHT, SL_BYTEORDER_LITTLEENDIAN, 1};
        SLDataSource source = {&queue, pcm};
        SLObjectItf player = nullptr;
        const SLresult rc = (*engine)->CreateAudioPlayer(engine, &player, &source, &sink, 0, nullptr, nullptr);
        if (rc == SL_RESULT_SUCCESS && player) (*player)->Destroy(player);
        need(rc == SL_RESULT_PARAMETER_INVALID && !player, channels == 0 ? "zero-channels" : "over-cap-channels");
    }
    (*mix)->Destroy(mix);
    (*engine_object)->Destroy(engine_object);
    __android_log_print(ANDROID_LOG_INFO, "armr", "ARMR_PCM_EX result=ok zero_channels_refused=1 over_cap_refused=1");
}
}

extern "C" void ANativeActivity_onCreate(ANativeActivity* activity, void* savedState, size_t savedStateSize) {
    probe();
    armr_signal_garden_original_onCreate(activity, savedState, savedStateSize);
}
