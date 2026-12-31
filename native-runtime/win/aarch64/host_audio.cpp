#include "host_audio.h"
#include "../../../crates/armr-audio-host/include/armr_aaudio.h"

#include <cstdio>
#include <cstdlib>

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#else
#include <dlfcn.h>
#include <limits.h>
#include <unistd.h>
#endif

namespace isomr {
namespace {

// Mirrors crates/armr-audio-host/include/armr_audio_host.h (ABI version 1).
struct ArmrAudioFormatV1 {
    std::uint32_t struct_size;
    std::uint32_t sample_rate;
    std::uint32_t channels;
    std::uint32_t container_bits;
    std::uint32_t valid_bits;
    std::uint32_t kind;
    std::uint32_t big_endian;
    std::uint32_t ring_frames_hint;
};
static_assert(sizeof(ArmrAudioFormatV1) == 32, "ABI v1 layout");

constexpr std::uint32_t kAbiVersion = 1;

using AbiVersionFn = std::uint32_t (*)();
using OpenFn = void* (*)(const ArmrAudioFormatV1*, char*, std::size_t);
using WriteFn = int (*)(void*, const std::uint8_t*, std::size_t,
                        std::uint32_t);
using SetPlayingFn = void (*)(void*, int);
using SetVolumeFn = int (*)(void*, std::int32_t, int);
using SetStereoPositionFn = int (*)(void*, int, std::int32_t);
using ClearFn = void (*)(void*);
using PlayedFramesFn = std::uint64_t (*)(void*);
using LostFn = int (*)(void*);
using CloseFn = void (*)(void*);
using DeviceInfoFn = int (*)(char*, std::size_t);

struct Library {
    bool loaded = false;
    const ArmrAAudioApi* aaudio = nullptr;
    std::string failure;
    OpenFn open = nullptr;
    WriteFn write = nullptr;
    SetPlayingFn set_playing = nullptr;
    SetVolumeFn set_volume = nullptr;
    int (*set_channel_gains)(void*, float, float) = nullptr;
    SetStereoPositionFn set_stereo_position = nullptr;
    ClearFn clear = nullptr;
    PlayedFramesFn played_frames = nullptr;
    LostFn lost = nullptr;
    CloseFn close = nullptr;
    DeviceInfoFn device_info = nullptr;
    std::uint32_t (*output_property)(std::uint32_t) = nullptr;
};

#ifdef _WIN32
// The variable's value as UTF-16, or empty when unset. (MSVC rejects getenv
// under /W4 /WX.)
std::wstring EnvironmentValue(const wchar_t* name) {
    const DWORD needed = GetEnvironmentVariableW(name, nullptr, 0);
    if (needed <= 1) return {};
    std::wstring value(needed, L'\0');
    const DWORD length = GetEnvironmentVariableW(name, value.data(), needed);
    if (length == 0 || length >= needed) return {};
    value.resize(length);
    return value;
}

bool AudioDisabledByEnvironment() {
    const std::wstring value = EnvironmentValue(L"ARMR_AUDIO");
    return !value.empty() && value[0] == L'0';
}
#else
bool AudioDisabledByEnvironment() {
    const char* value = std::getenv("ARMR_AUDIO");
    return value != nullptr && value[0] == '0';
}
#endif

#ifdef _WIN32
std::wstring DefaultLibraryPath() {
    std::wstring path(32768, L'\0');
    const DWORD length = GetModuleFileNameW(
        nullptr, path.data(), static_cast<DWORD>(path.size()));
    if (length == 0 || length >= path.size()) return L"armr_audio_host.dll";
    path.resize(length);
    const std::size_t slash = path.find_last_of(L"\\/");
    if (slash == std::wstring::npos) return L"armr_audio_host.dll";
    return path.substr(0, slash + 1) + L"armr_audio_host.dll";
}

void* LoadSymbol(HMODULE module, const char* name) {
    return reinterpret_cast<void*>(GetProcAddress(module, name));
}
#else
std::string DefaultLibraryPath() {
    char exe[PATH_MAX] = {0};
    const ssize_t length = readlink("/proc/self/exe", exe, sizeof(exe) - 1);
    if (length <= 0) return "libarmr_audio_host.so";
    std::string path(exe, static_cast<std::size_t>(length));
    const std::size_t slash = path.find_last_of('/');
    if (slash == std::string::npos) return "libarmr_audio_host.so";
    return path.substr(0, slash + 1) + "libarmr_audio_host.so";
}

void* LoadSymbol(void* module, const char* name) {
    return dlsym(module, name);
}
#endif

void TraceOpenStage(const char* stage) {
#ifdef _WIN32
    static const bool enabled = EnvironmentValue(L"ARMR_TRACE_AUDIO_OPEN") == L"1";
    if (enabled) {
        std::fprintf(stderr, "ARMR_AUDIO_OPEN stage=%s\n", stage);
        std::fflush(stderr);
    }
#else
    (void)stage;
#endif
}

Library LoadLibraryOnce() {
    Library lib;
    TraceOpenStage("plugin-lookup");
    if (AudioDisabledByEnvironment()) {
        lib.failure = "disabled by ARMR_AUDIO=0";
        return lib;
    }
#ifdef _WIN32
    std::wstring path = EnvironmentValue(L"ARMR_AUDIO_HOST_LIBRARY");
    if (path.empty()) path = DefaultLibraryPath();
    HMODULE module = LoadLibraryExW(path.c_str(), nullptr,
                                    LOAD_WITH_ALTERED_SEARCH_PATH);
    if (module == nullptr) {
        TraceOpenStage("plugin-missing");
        lib.failure = "armr_audio_host.dll not found next to the runtime";
        return lib;
    }
#else
    const char* override_path = std::getenv("ARMR_AUDIO_HOST_LIBRARY");
    const std::string path =
        (override_path != nullptr && override_path[0] != '\0')
            ? std::string(override_path)
            : DefaultLibraryPath();
    void* module = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
    if (module == nullptr) {
        const char* reason = dlerror();
        lib.failure = std::string("cannot load ") + path + ": " +
                      (reason != nullptr ? reason : "unknown error");
        return lib;
    }
#endif
    TraceOpenStage("plugin-loaded-binary");
    const auto version = reinterpret_cast<AbiVersionFn>(
        LoadSymbol(module, "armr_audio_abi_version"));
    if (version == nullptr || version() != kAbiVersion) {
        TraceOpenStage("plugin-abi-mismatch");
        lib.failure = "armr_audio_host has an unexpected ABI version";
        return lib;  // the module stays loaded; it is tiny and harmless
    }
    lib.open = reinterpret_cast<OpenFn>(
        LoadSymbol(module, "armr_audio_source_open"));
    lib.write = reinterpret_cast<WriteFn>(
        LoadSymbol(module, "armr_audio_source_write"));
    lib.set_playing = reinterpret_cast<SetPlayingFn>(
        LoadSymbol(module, "armr_audio_source_set_playing"));
    lib.set_volume = reinterpret_cast<SetVolumeFn>(
        LoadSymbol(module, "armr_audio_source_set_volume"));
    lib.set_channel_gains = reinterpret_cast<decltype(lib.set_channel_gains)>(
        LoadSymbol(module, "armr_audio_source_set_channel_gains"));
    lib.set_stereo_position = reinterpret_cast<SetStereoPositionFn>(
        LoadSymbol(module, "armr_audio_source_set_stereo_position"));
    lib.clear = reinterpret_cast<ClearFn>(
        LoadSymbol(module, "armr_audio_source_clear"));
    lib.played_frames = reinterpret_cast<PlayedFramesFn>(
        LoadSymbol(module, "armr_audio_source_played_frames"));
    lib.lost = reinterpret_cast<LostFn>(LoadSymbol(module, "armr_audio_source_lost"));
    lib.close = reinterpret_cast<CloseFn>(
        LoadSymbol(module, "armr_audio_source_close"));
    // Optional: an older plugin can still play; its properties are unknown.
    lib.output_property = reinterpret_cast<decltype(lib.output_property)>(
        LoadSymbol(module,"armr_audio_output_property_v1"));
    lib.device_info = reinterpret_cast<DeviceInfoFn>(
        LoadSymbol(module, "armr_audio_device_info"));
    if (lib.open == nullptr || lib.write == nullptr ||
        lib.set_playing == nullptr || lib.clear == nullptr ||
        lib.played_frames == nullptr || lib.close == nullptr ||
        lib.device_info == nullptr) {
        TraceOpenStage("plugin-missing-entry");
        lib.failure = "armr_audio_host is missing an entry point";
        return lib;
    }
    const auto get_aaudio = reinterpret_cast<decltype(&armr_aaudio_get_api)>(
        LoadSymbol(module, "armr_aaudio_get_api"));
    if (get_aaudio) {
        const auto* a = get_aaudio(1);
        if (a && a->size >= offsetof(ArmrAAudioApi, enable_callbacks) && a->count > 0 &&
            a->count <= 256 && a->name && a->open && a->cancel && a->close &&
            a->dispatch) lib.aaudio = a;
    }
    TraceOpenStage("plugin-loaded");
    lib.loaded = true;
    return lib;
}

const Library& GetLibrary() {
    // Never destroyed: a source closed during static destruction must still
    // find valid entry points.
    static const Library* const library = new Library(LoadLibraryOnce());
    return *library;
}

}  // namespace

const ArmrAAudioApi* HostAAudioApi() noexcept {
    try { return GetLibrary().aaudio; } catch (...) { return nullptr; }
}

HostAudioSource::~HostAudioSource() noexcept {
    if (handle_ != nullptr) GetLibrary().close(handle_);
}

HostAudioWrite HostAudioSource::Write(const void* data, std::size_t size,
                                      std::uint32_t timeout_ms) noexcept {
    return static_cast<HostAudioWrite>(GetLibrary().write(
        handle_, static_cast<const std::uint8_t*>(data), size, timeout_ms));
}

void HostAudioSource::SetPlaying(bool playing) noexcept {
    GetLibrary().set_playing(handle_, playing ? 1 : 0);
}

bool HostAudioSource::HasVolumeControl() const noexcept {
    return GetLibrary().set_volume != nullptr;
}

bool HostAudioSource::SetVolume(std::int16_t millibels, bool muted) noexcept {
    const auto setter = GetLibrary().set_volume;
    return setter != nullptr && setter(handle_, millibels, muted ? 1 : 0) == 1;
}

int HostAudioSource::SetChannelGains(float left, float right) noexcept {
    const auto set = GetLibrary().set_channel_gains;
    return set ? set(handle_, left, right) : -1;
}

bool HostAudioSource::HasStereoPositionControl() const noexcept {
    return GetLibrary().set_stereo_position != nullptr;
}

bool HostAudioSource::SetStereoPosition(bool enabled, std::int16_t position) noexcept {
    const auto setter=GetLibrary().set_stereo_position;
    return setter && setter(handle_, enabled ? 1 : 0, position) == 1;
}

bool HostAudioSource::HasLossReport() const noexcept { return GetLibrary().lost != nullptr; }
bool HostAudioSource::DeviceLost() const noexcept {
    const auto lost = GetLibrary().lost;
    return lost && lost(handle_) != 0;
}
void HostAudioSource::Clear() noexcept { GetLibrary().clear(handle_); }

std::uint64_t HostAudioSource::PlayedFrames() noexcept {
    return GetLibrary().played_frames(handle_);
}

std::unique_ptr<HostAudioSource> OpenHostAudioSource(
    const HostAudioFormat& format, std::string* error) {
    const Library& lib = GetLibrary();
    if (!lib.loaded) {
        if (error != nullptr) *error = lib.failure;
        return nullptr;
    }
    ArmrAudioFormatV1 abi{};
    abi.struct_size = sizeof(abi);
    abi.sample_rate = format.sample_rate;
    abi.channels = format.channels;
    abi.container_bits = format.container_bits;
    abi.valid_bits = format.valid_bits;
    abi.kind = static_cast<std::uint32_t>(format.kind);
    abi.big_endian = format.big_endian ? 1U : 0U;
    abi.ring_frames_hint = format.ring_frames_hint;
    char message[256] = {0};
    TraceOpenStage("host-open-enter");
    void* handle = lib.open(&abi, message, sizeof(message));
    if (handle == nullptr) {
        TraceOpenStage("host-open-failed");
        if (error != nullptr) *error = message;
        return nullptr;
    }
    try {
        auto source = std::make_unique<HostAudioSource>(handle);
        TraceOpenStage("host-source-opened");
        return source;
    } catch (...) {
        lib.close(handle);
        TraceOpenStage("host-source-alloc-failed");
        if (error != nullptr) *error = "out of memory";
        return nullptr;
    }
}

std::uint32_t HostAudioOutputProperty(std::uint32_t selector) noexcept {
    try {
        const Library& lib=GetLibrary();
        return lib.loaded && lib.output_property ? lib.output_property(selector) : 0;
    } catch (...) { return 0; }
}

std::string HostAudioDeviceInfo() {
    const Library& lib = GetLibrary();
    if (!lib.loaded) return {};
    char buffer[256] = {0};
    if (lib.device_info(buffer, sizeof(buffer)) == 0) return {};
    return buffer;
}

}  // namespace isomr
