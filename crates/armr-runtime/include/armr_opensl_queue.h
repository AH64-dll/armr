#pragma once
#include "armr_audio_wave.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrSlQueue ArmrSlQueue;
typedef int32_t (*ArmrSlReadGuest)(void*,uint64_t,uint8_t*,size_t);
typedef struct ArmrSlQueueFormat { uint32_t rate,channels,container,valid_bits,kind,big_endian,bytes_per_frame,slots; } ArmrSlQueueFormat;
uint32_t armr_slq_parse_pcm_v1(uint32_t locator,uint32_t slots,uint64_t address,void*,ArmrSlReadGuest,ArmrSlQueueFormat*);
enum {ARMR_SLQ_GET_MODE=0,ARMR_SLQ_SET_MODE=1,ARMR_SLQ_POSITION_MS=2,ARMR_SLQ_CLEAR=3,
      ARMR_SLQ_CALLBACK=4,ARMR_SLQ_COUNTS=5,ARMR_SLQ_SHUTDOWN=6,ARMR_SLQ_SINK_FAILED=7};
ArmrSlQueue* armr_slq_open_v1(uint32_t rate,uint32_t bytes_per_frame,uint32_t capacity,const ArmrWaveSink* sink);
uint32_t armr_slq_enqueue_v1(const ArmrSlQueue*,uint64_t address,uint64_t bytes,void*,ArmrSlReadGuest);
/* COUNTS packs the completed buffer index in the top 32 bits and pending count below. */
int64_t armr_slq_control_v1(const ArmrSlQueue*,uint32_t operation,uint64_t,uint64_t);
/* Single managed guest worker only. 1=completion, 0=shutdown, -1=error.
   SHUTDOWN wakes next; join the waiter before close. */
int32_t armr_slq_next_v1(const ArmrSlQueue*,uint64_t callback_and_context[2]);
void armr_slq_close_v1(ArmrSlQueue*);
#ifdef __cplusplus
}
#endif
