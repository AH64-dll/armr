#pragma once
// Adapter to the same redistributable libvorbisfile already linked into both
// native hosts. No ambient file access, game-specific logic or guest code.
#include "armr_audio_wave.h"
#include <vorbis/vorbisfile.h>
#include <climits>
#include <cstdint>
#include <cstddef>
#include <limits>
#include <memory>
#include <new>

namespace isomr {
namespace native_vorbis {
struct Decoder {
    ArmrVorbisInputApi input{};
    OggVorbis_File stream{};
    bool opened=false;
    ogg_int64_t frames=0;
    std::size_t frame_bytes=0;
    ~Decoder() { if(opened) ov_clear(&stream); }
};

inline std::size_t Read(void* dst, std::size_t size, std::size_t count, void* opaque) {
    if (!dst || !opaque || !size || count > SIZE_MAX / size) return 0;
    const auto& input = static_cast<Decoder*>(opaque)->input;
    return input.read(input.ctx, static_cast<std::uint8_t*>(dst), size*count)/size;
}
inline int Seek(void* opaque, ogg_int64_t delta, int origin) {
    const auto& input = static_cast<Decoder*>(opaque)->input;
    return input.seek(input.ctx, delta, origin);
}
inline long Tell(void* opaque) {
    const auto& input = static_cast<Decoder*>(opaque)->input;
    const auto at = input.tell(input.ctx);
    return at < 0 || at > LONG_MAX ? -1L : static_cast<long>(at);
}
inline void* Open(const ArmrVorbisInputApi* input, ArmrWaveInfo* out) noexcept {
    try {
        if (!input || !out) return nullptr;
        *out = {};
        auto decoder = std::unique_ptr<Decoder>(new(std::nothrow) Decoder);
        if (!decoder) return nullptr;
        decoder->input = *input;
        const ov_callbacks callbacks{Read,Seek,nullptr,Tell};
        if (ov_open_callbacks(decoder.get(), &decoder->stream, nullptr, 0, callbacks) != 0)
            return nullptr;
        decoder->opened=true;
        if (!ov_seekable(&decoder->stream) || ov_streams(&decoder->stream)!=1)
            return nullptr; // no multiplexed/chained format changes
        const auto* vi = ov_info(&decoder->stream,0);
        const auto frames = ov_pcm_total(&decoder->stream,-1);
        if (!vi || vi->channels<1 || vi->channels>2 || vi->rate<8000 ||
            vi->rate>192000 || frames<=0) return nullptr;
        decoder->frames=frames;
        decoder->frame_bytes=static_cast<std::size_t>(vi->channels)*2;
        *out={static_cast<std::uint32_t>(vi->rate), static_cast<std::uint32_t>(vi->channels),
            16,0,static_cast<std::uint64_t>(frames)};
        return decoder.release();
    } catch (...) { return nullptr; }
}
inline std::int32_t ReadFrames(void* opaque, std::uint64_t first,
                              std::uint8_t* dst, std::size_t length) noexcept {
    if (!opaque || !dst || !length || length>65536) return 0;
    auto* d=static_cast<Decoder*>(opaque);
    if (!d->frame_bytes || length % d->frame_bytes ||
        first>static_cast<std::uint64_t>(d->frames) ||
        length / d->frame_bytes > static_cast<std::uint64_t>(d->frames)-first) return 0;
    const auto frame=static_cast<ogg_int64_t>(first);
    if (ov_pcm_tell(&d->stream)!=frame && ov_pcm_seek(&d->stream,frame)!=0) return 0;
    std::size_t done=0;
    while(done<length) {
        int section=-1;
        // Interleaved little-endian signed 16-bit PCM. Report damaged data
        // rather than concealing a corrupt page with caller-visible silence.
        const auto read=ov_read(&d->stream,reinterpret_cast<char*>(dst+done),
            static_cast<int>(length-done),0,2,1,&section);
        if(read<=0 || section!=0 || static_cast<std::size_t>(read)>length-done ||
            static_cast<std::size_t>(read)%d->frame_bytes) return 0;
        done+=static_cast<std::size_t>(read);
    }
    return ov_pcm_tell(&d->stream)==frame+static_cast<ogg_int64_t>(length/d->frame_bytes) ? 1 : 0;
}
inline void Close(void* opaque) noexcept { delete static_cast<Decoder*>(opaque); }
inline const ArmrVorbisDecoderApi kApi{Open,ReadFrames,Close};
}
}
