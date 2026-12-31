#pragma once
#include "armr_runtime.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct ArmrWave ArmrWave;
typedef struct ArmrWaveInfo {
    uint32_t sample_rate, channels, bits, is_float;
    uint64_t frames;
} ArmrWaveInfo;
/* A view of an authorized mounted ALREADY OPEN guest fd, not a host fd.
   length=-1 means the remainder. Reads are positioned without moving the
   guest's file cursor; closing/reusing that fd cannot redirect the view. */
ArmrWave* armr_wave_open_fd_v1(const ArmrFiles*, int32_t fd, int64_t offset,
                               int64_t length, ArmrWaveInfo*);
/* Host-free file:/// URI mapped through an explicit guest mount only. */
ArmrWave* armr_wave_open_uri_v1(const ArmrFiles*, const uint8_t*, size_t, ArmrWaveInfo*);
/* Bounded, seekable compressed input owned by the Rust mounted-file view.
   The host codec receives only this capability, never a filename or guest ptr. */
typedef struct ArmrVorbisInputApi {
    void* ctx;
    size_t (*read)(void*, uint8_t*, size_t);
    int32_t (*seek)(void*, int64_t offset, int32_t origin);
    int64_t (*tell)(void*);
} ArmrVorbisInputApi;
typedef struct ArmrVorbisDecoderApi {
    void* (*open)(const ArmrVorbisInputApi*, ArmrWaveInfo*);
    int32_t (*read)(void*, uint64_t first_frame, uint8_t*, size_t);
    void (*close)(void*);
} ArmrVorbisDecoderApi;
/* OpenSL MIME/container selection and actual byte sniffing share the same
   retained mounted-file view as Java MediaPlayer. Exactly one of guest fd
   or file URI is supplied. A non-null empty MIME is not an omitted MIME. */
typedef struct ArmrWaveSource {
    uint32_t container;
    int32_t fd;
    int64_t offset, length;
    const uint8_t* uri; size_t uri_size;
    const uint8_t* mime; size_t mime_size;
} ArmrWaveSource;
ArmrWave* armr_wave_open_source_v1(const ArmrFiles*, const ArmrWaveSource*,
    const ArmrVorbisDecoderApi*, ArmrWaveInfo*);
ArmrWave* armr_wave_open_vorbis_fd_v1(const ArmrFiles*, int32_t fd, int64_t offset,
        int64_t length, const ArmrVorbisDecoderApi*, ArmrWaveInfo*);
ArmrWave* armr_wave_open_vorbis_uri_v1(const ArmrFiles*, const uint8_t*, size_t,
        const ArmrVorbisDecoderApi*, ArmrWaveInfo*);
/* Rust MP3-only decoder caches bounded PCM16; same mounted file capability. */
ArmrWave* armr_wave_open_mp3_fd_v1(const ArmrFiles*, int32_t fd, int64_t offset,
        int64_t length, ArmrWaveInfo*);
ArmrWave* armr_wave_open_mp3_uri_v1(const ArmrFiles*, const uint8_t*, size_t, ArmrWaveInfo*);
int32_t armr_wave_read_v1(const ArmrWave*, uint64_t first_frame, uint8_t*, size_t bytes);
void armr_wave_close_v1(ArmrWave*);
typedef struct ArmrWavePlay ArmrWavePlay;
typedef struct ArmrWaveSink {
    void* ctx;
    int32_t (*write)(void*, const uint8_t*, size_t); /* 1 accepted, 0 would block, -1 failed */
    void (*play)(void*,int32_t);
    void (*clear)(void*);
    uint64_t (*frames)(void*);
    int32_t (*lost)(void*);
} ArmrWaveSink;
enum { ARMR_WAVE_GET_STATE=0, ARMR_WAVE_SET_STATE=1, ARMR_WAVE_POSITION=2,
       ARMR_WAVE_DURATION=3, ARMR_WAVE_SEEK=4,
       ARMR_WAVE_SET_LOOP=5, ARMR_WAVE_GET_LOOP=6,
       ARMR_WAVE_SET_EVENTS=7, ARMR_WAVE_GET_EVENTS=8, ARMR_WAVE_SHUTDOWN=9,
       ARMR_WAVE_SET_MARKER=10, ARMR_WAVE_CLEAR_MARKER=11,
       ARMR_WAVE_GET_MARKER=12, ARMR_WAVE_SET_PERIOD=13, ARMR_WAVE_GET_PERIOD=14 };
/* Open clones the file capability. The host keeps the sink alive until
   close joins the feeder. Commands return value/success or negative SLresult. */
ArmrWavePlay* armr_wave_play_open_v1(const ArmrWave*, const ArmrWaveSink*);
int64_t armr_wave_play_command_v1(const ArmrWavePlay*, uint32_t command, uint32_t value);
/* All seek mode and whole-file loop validation is Rust-owned. Getter
   receives three result values in host memory for checked guest copyout. */
int64_t armr_wave_play_seek_v1(const ArmrWavePlay*, uint32_t slot, uint32_t a,
    uint32_t b, uint32_t c, uint32_t* result);
/* Natural drain emits HEADATEND; consumed marker/position crossings may also
   notify the managed guest worker.
   SHUTDOWN cancels the pending event and releases the sole next() waiter.
   The host must join that worker before reclaiming the transport. */
int64_t armr_wave_play_callback_v1(const ArmrWavePlay*, uint64_t function, uint64_t context);
int32_t armr_wave_play_next_v1(const ArmrWavePlay*, uint64_t* two_values);
/* Additive notification ABI: callback, context, specific Play event flag. */
int32_t armr_wave_play_next_event_v1(const ArmrWavePlay*, uint64_t* three_values);
void armr_wave_play_close_v1(ArmrWavePlay*);
#ifdef __cplusplus
}
#endif
