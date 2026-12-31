/* armr_audio_host.h: C ABI of the Rust audio output library (ABI version 1).
 *
 * Built from crates/armr-audio-host as armr_audio_host.dll (Windows) or
 * libarmr_audio_host.so (Linux). The ARMR runtime loads it at run time, so
 * nothing links against it directly; this header documents the contract.
 *
 * Threading: every function may be called from any thread. A source handle
 * must not be used after armr_audio_source_close. No Rust panic or unwind
 * ever crosses these functions.
 */
#ifndef ARMR_AUDIO_HOST_H
#define ARMR_AUDIO_HOST_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define ARMR_AUDIO_ABI_VERSION 1u

#define ARMR_AUDIO_KIND_SIGNED 0u
#define ARMR_AUDIO_KIND_UNSIGNED 1u
#define ARMR_AUDIO_KIND_FLOAT 2u

#define ARMR_AUDIO_WRITE_ACCEPTED 1
#define ARMR_AUDIO_WRITE_TIMED_OUT 0
#define ARMR_AUDIO_WRITE_INVALID (-1)
#define ARMR_AUDIO_WRITE_NO_DEVICE (-2)

typedef struct ArmrAudioFormat {
    uint32_t struct_size;      /* sizeof(ArmrAudioFormat) */
    uint32_t sample_rate;      /* Hz, 1000..768000 */
    uint32_t channels;         /* 1..8, interleaved */
    uint32_t container_bits;   /* 8, 16, 24 or 32 */
    uint32_t valid_bits;       /* 1..container_bits, left-justified */
    uint32_t kind;             /* ARMR_AUDIO_KIND_* */
    uint32_t big_endian;       /* 0 = little endian */
    uint32_t ring_frames_hint; /* 0 = 80 ms */
} ArmrAudioFormat;

typedef struct ArmrAudioSource ArmrAudioSource;

typedef uint32_t (*ArmrAudioAbiVersionFn)(void);
typedef ArmrAudioSource* (*ArmrAudioSourceOpenFn)(const ArmrAudioFormat* format,
                                                  char* err, size_t err_len);
typedef int (*ArmrAudioSourceWriteFn)(ArmrAudioSource* source,
                                      const uint8_t* data, size_t len,
                                      uint32_t timeout_ms);
typedef void (*ArmrAudioSourceSetPlayingFn)(ArmrAudioSource* source,
                                            int playing);
typedef int (*ArmrAudioSourceSetVolumeFn)(ArmrAudioSource* source,
                                         int32_t millibels, int muted);
typedef void (*ArmrAudioSourceClearFn)(ArmrAudioSource* source);
typedef uint64_t (*ArmrAudioSourcePlayedFramesFn)(ArmrAudioSource* source);
typedef void (*ArmrAudioSourceCloseFn)(ArmrAudioSource* source);
typedef int (*ArmrAudioDeviceInfoFn)(char* buf, size_t len);

uint32_t armr_audio_abi_version(void);
/* Opens the default output device on first use. NULL + message on failure. */
ArmrAudioSource* armr_audio_source_open(const ArmrAudioFormat* format,
                                        char* err, size_t err_len);
/* Copies a whole frame-aligned buffer, waiting up to timeout_ms for room.
 * Returns ARMR_AUDIO_WRITE_*; on TIMED_OUT nothing was copied. */
int armr_audio_source_write(ArmrAudioSource* source, const uint8_t* data,
                            size_t len, uint32_t timeout_ms);
void armr_audio_source_set_playing(ArmrAudioSource* source, int playing);
/* Optional additive v1 symbol. -32768 (silence)..0 (unity), mute = 0/1.
 * Applies before mixing; already queued audio and the playback clock remain.
 * Returns 1 on success or 0 for invalid arguments. */
int armr_audio_source_set_volume(ArmrAudioSource* source, int32_t millibels,
                                 int muted);
/* Optional ABI v1: two linear output gains for a mono/stereo input. */
int armr_audio_source_set_channel_gains(ArmrAudioSource* source, float left, float right);
/* Additive optional v1 symbol. Enable=0/1; position=-1000..1000.
 * Mono/stereo sources only. Alters the mix without rewriting queued samples. */
int armr_audio_source_set_stereo_position(ArmrAudioSource* source, int enabled,
                                           int32_t position);
void armr_audio_source_clear(ArmrAudioSource* source);
/* Optional v1 extension: nonzero after terminal device loss. */
int armr_audio_source_lost(ArmrAudioSource* source);
/* Cumulative source-rate frames consumed by the mixer, not hardware play-out. */
uint64_t armr_audio_source_played_frames(ArmrAudioSource* source);
void armr_audio_source_close(ArmrAudioSource* source);
/* "name|rate|channels" of the open device; returns 1 if one is open. */
int armr_audio_device_info(char* buf, size_t len);
/* Optional ABI v1 extension: 0 output Hz, 1 observed output period in frames;
 * zero return means unavailable. Does not create a playback stream. */
uint32_t armr_audio_output_property_v1(uint32_t selector);

#ifdef __cplusplus
}
#endif

#endif /* ARMR_AUDIO_HOST_H */
