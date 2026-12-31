#pragma once

// Real audio output for the native OpenSL ES layer.
//
// The device work lives in the Rust library crates/armr-audio-host, loaded
// at run time from the executable's directory (armr_audio_host.dll on
// Windows, libarmr_audio_host.so on Linux). ARMR_AUDIO_HOST_LIBRARY may name
// another path. ARMR_AUDIO=0 turns real output off. When the library or an
// output device is missing, OpenHostAudioSource returns null and the caller
// keeps its silent, timed playback.

#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>

struct ArmrAAudioApi;

namespace isomr {
// Optional v1 extension (null for older helpers). Does not open a device.
const ArmrAAudioApi* HostAAudioApi() noexcept;

enum class HostAudioSampleKind : std::uint32_t {
    kSigned = 0,
    kUnsigned = 1,
    kFloat = 2,
};

struct HostAudioFormat {
    std::uint32_t sample_rate = 0;
    std::uint32_t channels = 0;
    std::uint32_t container_bits = 0;
    std::uint32_t valid_bits = 0;
    HostAudioSampleKind kind = HostAudioSampleKind::kSigned;
    bool big_endian = false;
    std::uint32_t ring_frames_hint = 0;
};

enum class HostAudioWrite : int {
    kAccepted = 1,
    kTimedOut = 0,
    kInvalid = -1,
    kNoDevice = -2,
};

class HostAudioSource {
public:
    explicit HostAudioSource(void* handle) noexcept : handle_(handle) {}
    ~HostAudioSource() noexcept;
    HostAudioSource(const HostAudioSource&) = delete;
    HostAudioSource& operator=(const HostAudioSource&) = delete;

    // Copies the whole buffer into the device ring, waiting up to
    // timeout_ms for room. Nothing is copied unless kAccepted is returned.
    HostAudioWrite Write(const void* data, std::size_t size,
                         std::uint32_t timeout_ms) noexcept;
    void SetPlaying(bool playing) noexcept;
    // Older v1 backends may not implement the optional volume entry point.
    bool HasVolumeControl() const noexcept;
    bool SetVolume(std::int16_t millibels, bool muted) noexcept;
    // Returns -1 if this older optional audio helper lacks linear channel gains.
    int SetChannelGains(float left, float right) noexcept;
    bool HasStereoPositionControl() const noexcept;
    bool SetStereoPosition(bool enabled, std::int16_t position) noexcept;
    bool HasLossReport() const noexcept;
    bool DeviceLost() const noexcept;
    void Clear() noexcept;
    // Cumulative source frames pulled into output callbacks; excludes underrun silence.
    std::uint64_t PlayedFrames() noexcept;

private:
    void* handle_ = nullptr;
};

// Returns null (with a reason in *error) when real output is unavailable.
std::unique_ptr<HostAudioSource> OpenHostAudioSource(
    const HostAudioFormat& format, std::string* error);

// "name|rate|channels" of the open device, or empty.
std::string HostAudioDeviceInfo();
std::uint32_t HostAudioOutputProperty(std::uint32_t selector) noexcept;

}  // namespace isomr
