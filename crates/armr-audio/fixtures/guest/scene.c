/* MIT. First-party silent OpenSL ES compatibility fixture, using Android's real
   public 1.0.1 headers. No microphone, music, network, files or game assets. */
#include <SLES/OpenSLES.h>
#include <SLES/OpenSLES_Android.h>
static SLObjectItf engine, mix, player;
static SLEngineItf e;
static SLPlayItf play;
static SLAndroidSimpleBufferQueueItf queue;
static SLAndroidConfigurationItf cfg;
static unsigned callback_count, callback_bad;
static short silence[80];
static void completed(SLAndroidSimpleBufferQueueItf q,void *cookie) {
    if(q!=queue || cookie!=&callback_count)++callback_bad;
    SLAndroidSimpleBufferQueueState s={0};
    if((*q)->GetState(q,&s)!=SL_RESULT_SUCCESS || s.count!=0 || s.index!=1)++callback_bad;
    ++callback_count;
}
#define REQUIRE(x) do { if(!(x)) return 0; } while (0)
#define OK(x) REQUIRE((x)==SL_RESULT_SUCCESS)
__attribute__((visibility("default"))) SLObjectItf armr_audio_begin(void){
    OK(slCreateEngine(&engine,0,0,0,0,0));OK((*engine)->Realize(engine,SL_BOOLEAN_FALSE));
    OK((*engine)->GetInterface(engine,SL_IID_ENGINE,&e));
    OK((*e)->CreateOutputMix(e,&mix,0,0,0));OK((*mix)->Realize(mix,SL_BOOLEAN_FALSE));
    SLDataLocator_AndroidSimpleBufferQueue locator={SL_DATALOCATOR_ANDROIDSIMPLEBUFFERQUEUE,1};
    SLDataFormat_PCM fmt={SL_DATAFORMAT_PCM,1,SL_SAMPLINGRATE_8,SL_PCMSAMPLEFORMAT_FIXED_16,16,SL_SPEAKER_FRONT_CENTER,SL_BYTEORDER_LITTLEENDIAN};
    SLDataLocator_OutputMix output={SL_DATALOCATOR_OUTPUTMIX,mix};
    SLDataSource source={&locator,&fmt};SLDataSink sink={&output,0};
    const SLInterfaceID ids[]={SL_IID_ANDROIDSIMPLEBUFFERQUEUE,SL_IID_ANDROIDCONFIGURATION};
    const SLboolean required[]={SL_BOOLEAN_TRUE,SL_BOOLEAN_TRUE};
    OK((*e)->CreateAudioPlayer(e,&player,&source,&sink,2,ids,required));
    OK((*player)->GetInterface(player,SL_IID_ANDROIDCONFIGURATION,&cfg));
    SLuint32 mode=1;OK((*cfg)->SetConfiguration(cfg,(const SLchar*)"androidPerformanceMode",&mode,sizeof(mode)));
    OK((*player)->Realize(player,SL_BOOLEAN_FALSE));OK((*player)->GetInterface(player,SL_IID_PLAY,&play));
    OK((*player)->GetInterface(player,SL_IID_ANDROIDSIMPLEBUFFERQUEUE,&queue));
    OK((*queue)->RegisterCallback(queue,completed,&callback_count));
    OK((*queue)->Enqueue(queue,silence,sizeof(silence)));
    REQUIRE((*queue)->Enqueue(queue,silence,sizeof(silence))==SL_RESULT_BUFFER_INSUFFICIENT);
    OK((*play)->SetPlayState(play,SL_PLAYSTATE_PLAYING));return player;
}
__attribute__((visibility("default"))) unsigned armr_audio_finish(void){
    REQUIRE(callback_count==1 && !callback_bad);
    SLmillisecond pos=0;OK((*play)->GetPosition(play,&pos));REQUIRE(pos==10);
    OK((*play)->SetPlayState(play,SL_PLAYSTATE_STOPPED));OK((*play)->GetPosition(play,&pos));REQUIRE(pos==0);
    (*player)->Destroy(player);
    REQUIRE((*queue)->Enqueue(queue,silence,sizeof(silence))==SL_RESULT_PARAMETER_INVALID);
    (*mix)->Destroy(mix);(*engine)->Destroy(engine);return 1;
}
