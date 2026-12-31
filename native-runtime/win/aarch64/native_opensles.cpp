#include "native_opensles.h"
#include "host_vorbis_decoder.h"

#include "bionic_threads.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "host_audio.h"
#include "host_platform.h"
#include "rust_files.h"
#include "armr_opensl_queue.h"

#include <algorithm>

#include <array>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <limits>
#include <string_view>
#include <thread>
#include <utility>
#include <vector>

namespace isomr {
namespace {

// Opt-in, bounded to the player setup path. Emit constant stage names only:
// no device names, file paths, guest data, addresses or PCM.
void TracePlayerOpen(const char* stage) {
    static const bool enabled = host::EnvFlag("ARMR_TRACE_AUDIO_OPEN");
    if (enabled) {
        std::fprintf(stderr, "ARMR_OPENSL_OPEN stage=%s\n", stage);
        std::fflush(stderr);
    }
}

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

// Managed guest callbacks may destroy their own player. A thread-local identity
// stays meaningful even if another caller has already taken the join handle.
thread_local const void* callback_player = nullptr;
thread_local const NativeOpenSl* callback_runtime = nullptr;

constexpr std::string_view kObjectRealize =
    "__isomr_opensl_object_realize";
constexpr std::string_view kObjectGetState = "__isomr_opensl_object_get_state";
constexpr std::string_view kObjectGetInterface =
    "__isomr_opensl_object_get_interface";
constexpr std::string_view kObjectDestroy =
    "__isomr_opensl_object_destroy";
constexpr std::string_view kEngineCreateAudioPlayer =
    "__isomr_opensl_engine_create_audio_player";
constexpr std::string_view kEngineCreateOutputMix =
    "__isomr_opensl_engine_create_output_mix";
constexpr std::string_view kBufferQueueEnqueue =
    "__isomr_opensl_buffer_queue_enqueue";
constexpr std::string_view kBufferQueueClear =
    "__isomr_opensl_buffer_queue_clear";
constexpr std::string_view kBufferQueueGetState =
    "__isomr_opensl_buffer_queue_get_state";
constexpr std::string_view kBufferQueueRegisterCallback =
    "__isomr_opensl_buffer_queue_register_callback";
constexpr std::string_view kPlaySetState =
    "__isomr_opensl_play_set_state";
constexpr std::string_view kPlayGetState =
    "__isomr_opensl_play_get_state";
constexpr std::string_view kPlayGetPosition =
    "__isomr_opensl_play_get_position";
constexpr std::string_view kConfigurationSet =
    "__isomr_opensl_configuration_set";
constexpr std::string_view kConfigurationGet =
    "__isomr_opensl_configuration_get";

// OpenSLES.h SLVolumeItf_ vtable order. Stereo position uses the optional
// additive host plugin entry point, and reports unsupported on older mixers.
constexpr std::array<std::string_view, 9> kVolumeMethods{
    "__isomr_opensl_volume_set_level", "__isomr_opensl_volume_get_level",
    "__isomr_opensl_volume_get_max_level", "__isomr_opensl_volume_set_mute",
    "__isomr_opensl_volume_get_mute", "__isomr_opensl_volume_enable_stereo",
    "__isomr_opensl_volume_get_stereo_enabled", "__isomr_opensl_volume_set_stereo_position",
    "__isomr_opensl_volume_get_stereo_position"};

constexpr std::array<std::string_view, 8> kPlayEvents{
    "__isomr_opensl_play_register_callback",
    "__isomr_opensl_play_set_events",
    "__isomr_opensl_play_get_events",
    "__isomr_opensl_play_set_marker",
    "__isomr_opensl_play_clear_marker",
    "__isomr_opensl_play_get_marker",
    "__isomr_opensl_play_set_period",
    "__isomr_opensl_play_get_period"};
constexpr std::string_view kPlayGetDuration = "__isomr_opensl_play_get_duration";
constexpr std::string_view kSeek = "__isomr_opensl_seek_position";
constexpr std::string_view kLoopSet = "__isomr_opensl_seek_loop_set";
constexpr std::string_view kLoopGet = "__isomr_opensl_seek_loop_get";
constexpr std::uint32_t kDataLocatorUri = 1;
constexpr std::uint32_t kDataLocatorAndroidFd = 0x800007bcU;
constexpr std::uint32_t kSlContentUnsupported = 9;
constexpr std::uint32_t kSlResourceLost = 5;
struct UriLocator { std::uint32_t type, pad; std::uint64_t uri; };
struct FdLocator { std::uint32_t type; std::int32_t fd; std::int64_t offset, length; };
struct MimeFormat { std::uint32_t type, pad; std::uint64_t mime; std::uint32_t container, reserved; };
std::int32_t ReadGuestPcm(void* ctx, std::uint64_t address, std::uint8_t* out, std::size_t n) noexcept {
    try { return static_cast<GuestAddressSpace*>(ctx)->Read(address,out,n) ? 1 : 0; }
    catch (...) { return 0; }
}
using Wave = std::unique_ptr<ArmrWave, decltype(&armr_wave_close_v1)>;
constexpr std::uint32_t kDataLocatorOutputMix = 4;
constexpr std::size_t kMaximumInterfaces = 16;


struct SlDataPointerPair {
    std::uint64_t locator = 0;
    std::uint64_t format = 0;
};

struct SlOutputMixLocator {
    std::uint32_t locator_type = 0;
    std::uint32_t padding = 0;
    std::uint64_t output_mix = 0;
};

struct PlayerConfiguration {
    std::uint64_t output_mix = 0;
    std::uint32_t queue_capacity = 0;
    std::uint32_t sample_rate_hz = 0;
    std::uint32_t bytes_per_frame = 0;
    bool queue_requested = false;
    bool configuration_requested = false;
    bool volume_requested = false;
    bool volume_required = false;
    bool seek_requested = false;
    Wave wave{nullptr, armr_wave_close_v1};
    ArmrWaveInfo wave_info{};
    HostAudioFormat host_format;
};

}  // namespace

struct NativeOpenSl::Player {
    bool queue_requested = false;
    bool configuration_requested = false;
    bool volume_requested = false;
    bool seek_requested = false;
    std::uint32_t source_channels = 0;
    std::uint64_t play_handle = 0;
    std::uint64_t queue_handle = 0;
    std::uint64_t configuration_handle = 0;
    std::mutex mutex;
    std::thread worker;
    std::condition_variable finished;
    bool worker_done = true;
    std::string worker_error;
    bool stop = false;
    // Transports are destroyed before the native endpoint they reference.
    std::unique_ptr<HostAudioSource> sink;
    std::unique_ptr<ArmrSlQueue, decltype(&armr_slq_close_v1)> queue{nullptr, armr_slq_close_v1};
    std::unique_ptr<ArmrWavePlay, decltype(&armr_wave_play_close_v1)> media{nullptr, armr_wave_play_close_v1};
};

NativeOpenSl::NativeOpenSl(GuestHeap* heap,
                           GuestAddressSpace* address_space,
                           NativeOpenSlMode mode, BionicThreads* threads, BionicFileSystem* files)
    : heap_(heap), address_space_(address_space), mode_(mode),
      threads_(threads), files_(files),
      handles_(armr_sl_handles_create_v1(), armr_sl_handles_destroy_v1) {}

NativeOpenSl::~NativeOpenSl() noexcept {
    if (!shutdown_) (void)Shutdown(nullptr);
}

bool NativeOpenSl::RegisterHandler(
    Aarch64ImportRegistry* registry, std::string name,
    bool (NativeOpenSl::*handler)(Aarch64ImportRegistry::Registers*,
                                  std::string*),
    std::string* error) {
    return registry->Register(
        std::move(name),
        [this, handler](Aarch64ImportRegistry::Registers* registers,
                        std::string* dispatch_error) {
            return (this->*handler)(registers, dispatch_error);
        },
        error);
}

bool NativeOpenSl::RegisterIids(Aarch64ImportRegistry* registry,
                                std::string* error) {
    for (std::uint32_t i = 0; i < armr_sl_iid_count_v1(); ++i) {
        ArmrSlIidDefinition definition{};
        if (armr_sl_iid_definition_v1(i, &definition) != kSlResultSuccess) return false;
        const std::uint64_t token_address = heap_->AllocatePinned(sizeof(definition.uuid));
        if (token_address == 0) {
            SetError(error, "native OpenSL IID token allocation failed");
            return false;
        }
        iid_allocations_.push_back(token_address);
        if (!heap_->Write(token_address, definition.uuid, sizeof(definition.uuid))) {
            SetError(error, "native OpenSL IID token write failed");
            return false;
        }
        const std::uint64_t symbol_address =
            heap_->AllocatePinned(sizeof(token_address));
        if (symbol_address == 0) {
            SetError(error, "native OpenSL IID symbol allocation failed");
            return false;
        }
        iid_allocations_.push_back(symbol_address);
        if (!heap_->Write(symbol_address, &token_address,
                          sizeof(token_address)) ||
            !registry->RegisterDataAddress(std::string(definition.symbol),
                                           symbol_address, error))
            return false;

    }
    return true;
}

bool NativeOpenSl::RegisterImports(Aarch64ImportRegistry* registry,
                                   std::string* error) {
    if (mode_ == NativeOpenSlMode::kDisabled) return true;
    if (heap_ == nullptr || address_space_ == nullptr || threads_ == nullptr ||
        registry == nullptr || registry_ != nullptr || shutdown_) {
        SetError(error, "native OpenSL timed-discard configuration is invalid");
        return false;
    }
    if (!registry->Register(std::string(kSeek), [this](auto* r, std::string*) {
            return SeekMethod(0, r); }, error) ||
        !registry->Register(std::string(kLoopSet), [this](auto* r, std::string*) {
            return SeekMethod(1, r); }, error) ||
        !registry->Register(std::string(kLoopGet), [this](auto* r, std::string*) {
            return SeekMethod(2, r); }, error) ||
        !RegisterHandler(registry, std::string(kPlayGetDuration),
                         &NativeOpenSl::PlayGetDuration, error) ||
        !RegisterIids(registry, error) ||
        !RegisterHandler(registry, "slCreateEngine",
                         &NativeOpenSl::SlCreateEngine, error) ||
        !RegisterHandler(registry, std::string(kObjectRealize),
                         &NativeOpenSl::ObjectRealize, error) ||
        !RegisterHandler(registry, std::string(kObjectGetState),
                         &NativeOpenSl::ObjectGetState, error) ||
        !RegisterHandler(registry, std::string(kObjectGetInterface),
                         &NativeOpenSl::ObjectGetInterface, error) ||
        !RegisterHandler(registry, std::string(kObjectDestroy),
                         &NativeOpenSl::ObjectDestroy, error) ||
        !RegisterHandler(registry, std::string(kEngineCreateAudioPlayer),
                         &NativeOpenSl::EngineCreateAudioPlayer, error) ||
        !RegisterHandler(registry, std::string(kEngineCreateOutputMix),
                         &NativeOpenSl::EngineCreateOutputMix, error) ||
        !RegisterHandler(registry, std::string(kBufferQueueEnqueue),
                         &NativeOpenSl::BufferQueueEnqueue, error) ||
        !RegisterHandler(registry, std::string(kBufferQueueClear),
                         &NativeOpenSl::BufferQueueClear, error) ||
        !RegisterHandler(registry, std::string(kBufferQueueGetState),
                         &NativeOpenSl::BufferQueueGetState, error) ||
        !RegisterHandler(registry, std::string(kBufferQueueRegisterCallback),
                         &NativeOpenSl::BufferQueueRegisterCallback, error) ||
        !RegisterHandler(registry, std::string(kPlaySetState),
                         &NativeOpenSl::PlaySetState, error) ||
        !RegisterHandler(registry, std::string(kPlayGetState),
                         &NativeOpenSl::PlayGetState, error) ||
        !RegisterHandler(registry, std::string(kPlayGetPosition),
                         &NativeOpenSl::PlayGetPosition, error) ||
        !RegisterHandler(registry, std::string(kConfigurationSet),
                         &NativeOpenSl::ConfigurationSet, error) ||
        !RegisterHandler(registry, std::string(kConfigurationGet),
                         &NativeOpenSl::ConfigurationGet, error)) {
        (void)ReleaseIids(nullptr);
        return false;
    }
    for (std::size_t slot = 0; slot < kVolumeMethods.size(); ++slot) {
        if (!registry->Register(std::string(kVolumeMethods[slot]),
                [this, slot](Aarch64ImportRegistry::Registers* r, std::string*) {
                    return VolumeMethod(slot, r);
                }, error)) {
            (void)ReleaseIids(nullptr);
            return false;
        }
    }
    for (std::size_t slot = 0; slot < kPlayEvents.size(); ++slot) {
        if (!registry->Register(std::string(kPlayEvents[slot]),
                [this, slot](auto* r, std::string*) { return PlayEventsMethod(slot, r); }, error)) {
            (void)ReleaseIids(nullptr);
            return false;
        }
    }
    registry_ = registry;
    return true;
}

SlResult NativeOpenSl::Negotiate(std::uint32_t target, std::uint64_t count, std::uint64_t ids,
                                 std::uint64_t required, std::uint32_t* flags) const {
    std::array<ArmrSlIidRequest, kMaximumInterfaces> requests{};
    if (count > requests.size() || (count &&
        (!ids || !required || ids > UINT64_MAX - count * sizeof(std::uint64_t) ||
         required > UINT64_MAX - count * sizeof(std::uint32_t)))) return kSlResultParameterInvalid;
    for (std::size_t i = 0; i < count; ++i) {
        std::uint64_t iid = 0;
        if (!address_space_->Read(ids + i * sizeof(iid), &iid, sizeof(iid)) || !iid ||
            !address_space_->Read(iid, requests[i].uuid, sizeof(requests[i].uuid)) ||
            !address_space_->Read(required + i * sizeof(std::uint32_t), &requests[i].required,
                                  sizeof(requests[i].required))) return kSlResultParameterInvalid;
    }
    return armr_sl_negotiate_v1(target, requests.data(), static_cast<std::size_t>(count), flags);
}

NativeOpenSl::ObjectResources* NativeOpenSl::FindInterfaceOwnerLocked(
    std::uint64_t handle, InterfaceKind kind, bool require_realized,
    SlResult* result, bool* realized) {
    if (shutdown_ || !handles_) {
        *result = kSlResultParameterInvalid;
        return nullptr;
    }
    ArmrSlHandleView view{};
    *result = armr_sl_handles_owner_v1(handles_.get(), handle,
        static_cast<std::uint32_t>(kind), require_realized ? 1U : 0U, &view);
    if (*result != kSlResultSuccess) return nullptr;
    const auto found = resources_.find(view.handle);
    if (found == resources_.end()) {
        *result = kSlResultInternalError;
        return nullptr;
    }
    if (realized) *realized = view.realized != 0;
    return &found->second;
}

void NativeOpenSl::DiscardUnpublishedLocked(std::uint64_t object) {
    if (armr_sl_handles_remove_v1(handles_.get(), object, 0) == kSlResultSuccess)
        resources_.erase(object);
}

bool NativeOpenSl::CreateObjectLocked(
    ObjectKind kind, std::uint64_t engine, std::uint64_t mix,
    std::shared_ptr<Player> player,
    const Aarch64ImportRegistry& registry, std::uint64_t* address,
    std::string* error) {
    static_assert(static_cast<std::uint32_t>(ObjectKind::kEngine) == 0 &&
                  static_cast<std::uint32_t>(ObjectKind::kOutputMix) == 1 &&
                  static_cast<std::uint32_t>(ObjectKind::kAudioPlayer) == 2);
    static_assert(static_cast<std::uint32_t>(InterfaceKind::kEngine) == 0 &&
                  static_cast<std::uint32_t>(InterfaceKind::kPlay) == 1 &&
                  static_cast<std::uint32_t>(InterfaceKind::kBufferQueue) == 2 &&
                  static_cast<std::uint32_t>(InterfaceKind::kConfiguration) == 3 &&
                  static_cast<std::uint32_t>(InterfaceKind::kVolume) == 4 &&
                  static_cast<std::uint32_t>(InterfaceKind::kSeek) == 5);
    if (address == nullptr) {
        SetError(error, "native OpenSL object output is null");
        return false;
    }
    auto object_table = std::make_unique<GuestFunctionTable>(heap_, 10, error);
    if (!object_table->valid()) return false;
    for (std::size_t slot = 0; slot < 10; ++slot) {
        bool assigned = true;
        if (slot == 0)
            assigned = object_table->AssignSlot(slot, kObjectRealize,
                                                registry, error);
        else if (slot == 2)
            assigned = object_table->AssignSlot(slot, kObjectGetState, registry, error);
        else if (slot == 3)
            assigned = object_table->AssignSlot(slot, kObjectGetInterface,
                                                registry, error);
        else if (slot == 6)
            assigned = object_table->AssignSlot(slot, kObjectDestroy,
                                                registry, error);
        else
            assigned = object_table->AssignNullSlot(slot, error);
        if (!assigned) return false;
    }
    if (!object_table->Seal(error)) return false;

    ObjectResources new_object;
    std::vector<ArmrSlHandleBinding> bindings;
    new_object.object_table = std::move(object_table);
    new_object.player = std::move(player);

    const auto add_interface =
        [&](InterfaceKind interface_kind, std::size_t slots,
            std::initializer_list<std::pair<std::size_t, std::string_view>>
                handlers) {
            auto table =
                std::make_unique<GuestFunctionTable>(heap_, slots, error);
            if (!table->valid()) return false;
            for (std::size_t slot = 0; slot < slots; ++slot) {
                std::string_view handler;
                for (const auto& entry : handlers) {
                    if (entry.first == slot) {
                        handler = entry.second;
                        break;
                    }
                }
                const bool assigned =
                    handler.empty()
                        ? table->AssignNullSlot(slot, error)
                        : table->AssignSlot(slot, handler, registry, error);
                if (!assigned) return false;
            }
            if (!table->Seal(error)) return false;
            bindings.push_back({table->object_address(),
                static_cast<std::uint32_t>(interface_kind), 0});
            new_object.interfaces.push_back(std::move(table));
            return true;
        };

    if (kind == ObjectKind::kEngine &&
        !add_interface(InterfaceKind::kEngine, 15,
                       {{2, kEngineCreateAudioPlayer},
                        {7, kEngineCreateOutputMix}}))
        return false;
    if (kind == ObjectKind::kAudioPlayer) {
        if (!new_object.player ||
            !add_interface(InterfaceKind::kPlay, 12,
                           {{0, kPlaySetState},
                            {1, kPlayGetState},
                            {2, kPlayGetDuration}, {3, kPlayGetPosition},
                            {4, kPlayEvents[0]}, {5, kPlayEvents[1]}, {6, kPlayEvents[2]},
                            {7, kPlayEvents[3]}, {8, kPlayEvents[4]}, {9, kPlayEvents[5]},
                            {10, kPlayEvents[6]}, {11, kPlayEvents[7]}}) ||
            (new_object.player->seek_requested &&
             !add_interface(InterfaceKind::kSeek, 3,
                            {{0, kSeek}, {1, kLoopSet}, {2, kLoopGet}})) ||
            (new_object.player->queue_requested &&
             !add_interface(InterfaceKind::kBufferQueue, 4,
                            {{0, kBufferQueueEnqueue},
                             {1, kBufferQueueClear},
                             {2, kBufferQueueGetState},
                             {3, kBufferQueueRegisterCallback}})) ||
            (new_object.player->volume_requested &&
             !add_interface(InterfaceKind::kVolume, 9,
                            {{0, kVolumeMethods[0]}, {1, kVolumeMethods[1]},
                             {2, kVolumeMethods[2]}, {3, kVolumeMethods[3]},
                             {4, kVolumeMethods[4]}, {5, kVolumeMethods[5]},
                             {6, kVolumeMethods[6]}, {7, kVolumeMethods[7]},
                             {8, kVolumeMethods[8]}})) ||
            (new_object.player->configuration_requested &&
             !add_interface(InterfaceKind::kConfiguration, 4,
                            {{0, kConfigurationSet},
                             {1, kConfigurationGet}})))
            return false;
    }

    const std::uint64_t object_handle =
        new_object.object_table->object_address();
    if (new_object.player) {
        for (const auto& binding : bindings) {
            const auto interface_kind = static_cast<InterfaceKind>(binding.kind);
            if (interface_kind == InterfaceKind::kPlay)
                new_object.player->play_handle = binding.handle;
            else if (interface_kind == InterfaceKind::kBufferQueue)
                new_object.player->queue_handle = binding.handle;
            else if (interface_kind == InterfaceKind::kConfiguration)
                new_object.player->configuration_handle = binding.handle;
        }
    }
    const auto [inserted, ok] =
        resources_.emplace(object_handle, std::move(new_object));
    if (!ok) {
        SetError(error, "native OpenSL resource insertion failed");
        return false;
    }
    const ArmrSlHandleView view{object_handle, engine, mix,
                              static_cast<std::uint32_t>(kind), 0};
    if (armr_sl_handles_add_v1(handles_.get(), &view, bindings.data(), bindings.size())
        != kSlResultSuccess) {
        resources_.erase(inserted);
        SetError(error, "native OpenSL handle registry refused object");
        return false;
    }
    *address = object_handle;
    return true;
}

bool NativeOpenSl::WriteResultPointer(std::uint64_t output,
                                      std::uint64_t value,
                                      SlResult* result) const {
    if (result == nullptr) return false;
    if (output == 0 || !address_space_->Write(output, &value, sizeof(value))) {
        *result = kSlResultParameterInvalid;
        return false;
    }
    return true;
}

bool NativeOpenSl::SlCreateEngine(Aarch64ImportRegistry::Registers* r,
                                  std::string*) {
    SlResult result = kSlResultSuccess;
    if (r == nullptr || !WriteResultPointer((*r)[0], 0, &result) ||
        (*r)[1] != 0) {
        if (r != nullptr)
            (*r)[0] = result == kSlResultSuccess
                          ? kSlResultParameterInvalid
                          : result;
        return true;
    }
    std::uint32_t flags = 0;
    result = Negotiate(0, (*r)[3], (*r)[4], (*r)[5], &flags);
    if (result != kSlResultSuccess) { (*r)[0] = result; return true; }
    std::scoped_lock lock(mutex_);
    std::uint64_t object = 0;
    std::string ignored;
    if (shutdown_ || registry_ == nullptr ||
        !CreateObjectLocked(ObjectKind::kEngine, 0, 0, nullptr, *registry_,
                            &object, &ignored)) {
        (*r)[0] = kSlResultMemoryFailure;
        return true;
    }
    if (!address_space_->Write((*r)[0], &object, sizeof(object))) {
        DiscardUnpublishedLocked(object);
        (*r)[0] = kSlResultParameterInvalid;
        return true;
    }
    (*r)[0] = kSlResultSuccess;
    return true;
}

bool NativeOpenSl::ObjectRealize(Aarch64ImportRegistry::Registers* r,
                                 std::string*) {
    std::scoped_lock lock(mutex_);
    if (!r || shutdown_ || (*r)[1] > 1) {
        if (r) (*r)[0] = kSlResultParameterInvalid;
        return true;
    }
    if ((*r)[1] == 1) {
        // No async object worker/callback registration in this host. Don't
        // mutate the object synchronously and report asynchronous success.
        std::uint32_t ignored = 0;
        const auto known = armr_sl_handles_state_v1(handles_.get(), (*r)[0], &ignored);
        (*r)[0] = known == kSlResultSuccess ? kSlResultFeatureUnsupported : known;
        return true;
    }
    (*r)[0] = armr_sl_handles_realize_v1(handles_.get(), (*r)[0]);
    return true;
}

bool NativeOpenSl::ObjectGetState(Aarch64ImportRegistry::Registers* r, std::string*) {
    if (!r) return false;
    const std::scoped_lock lock(mutex_);
    std::uint32_t state = 0;
    SlResult rc = shutdown_ || !(*r)[1] ? kSlResultParameterInvalid :
        armr_sl_handles_state_v1(handles_.get(), (*r)[0], &state);
    if (rc == kSlResultSuccess && !address_space_->Write((*r)[1], &state, sizeof(state)))
        rc = kSlResultParameterInvalid;
    (*r)[0] = rc;
    return true;
}

bool NativeOpenSl::ObjectGetInterface(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    SlResult result = kSlResultSuccess;
    if (r == nullptr || !WriteResultPointer((*r)[2], 0, &result)) {
        if (r != nullptr) (*r)[0] = result;
        return true;
    }
    std::scoped_lock lock(mutex_);
    if (shutdown_) {
        (*r)[0] = kSlResultParameterInvalid;
        return true;
    }
    std::uint64_t interface_handle = 0;
    std::array<std::uint8_t,16> iid{};
    if (!(*r)[1] || !address_space_->Read((*r)[1], iid.data(), iid.size())) {
        (*r)[0] = kSlResultParameterInvalid;
        return true;
    }
    result = armr_sl_handles_get_v1(handles_.get(), (*r)[0], armr_sl_iid_kind_v1(iid.data()), &interface_handle);
    if (result == kSlResultSuccess &&
        !address_space_->Write((*r)[2], &interface_handle, sizeof(interface_handle)))
        result = kSlResultParameterInvalid;
    (*r)[0] = result;
    return true;
}

bool NativeOpenSl::StartWorkerLocked(const std::shared_ptr<Player>& player) {
    // Both runtime and player locks are held. Publish before releasing the
    // runtime lock so Shutdown includes this worker in its lifetime fence.
    if (!player->worker_done || player->worker.joinable()) return !player->stop;
    try {
        player->worker_done = false;
        player->worker = std::thread([this, owner=std::shared_ptr<Player>(player)]() mutable {
            callback_player = owner.get();
            callback_runtime = this;
            PlayerWorkerMain(owner);
            callback_player = nullptr;
            callback_runtime = nullptr;
            {
                const std::lock_guard lock(owner->mutex);
                owner->worker_done = true;
                owner->finished.notify_all();
            }
            owner.reset();
            const std::lock_guard runtime_lock(mutex_);
            --active_workers_;
            workers_drained_.notify_all();
        });
        ++active_workers_;
        return true;
    } catch (...) {
        player->worker_done = true;
        return false;
    }
}

void NativeOpenSl::StopAndJoinPlayer(
    const std::shared_ptr<Player>& player) noexcept {
    if (!player) return;
    std::thread joining;
    {
        std::unique_lock lock(player->mutex);
        player->stop = true;
        if (player->media)
            armr_wave_play_command_v1(player->media.get(), ARMR_WAVE_SHUTDOWN, 0);
        if (player->queue) armr_slq_control_v1(player->queue.get(), ARMR_SLQ_SHUTDOWN, 0, 0);
        if (callback_player == player.get()) {
            // A join cannot happen on this thread. The worker retains its Player
            // until the managed guest frame unwinds; Shutdown fences even workers
            // whose guest-visible objects have already disappeared.
            if (player->worker.joinable()) player->worker.detach();
            return;
        }
        if (player->worker.joinable()) joining = std::move(player->worker);
        else player->finished.wait(lock, [&] { return player->worker_done; });
    }
    if (joining.joinable()) joining.join();
}

bool NativeOpenSl::ObjectDestroy(Aarch64ImportRegistry::Registers* r,
                                 std::string* error) {
    if (r == nullptr) {
        SetError(error, "native OpenSL Destroy registers are null");
        return false;
    }
    std::fprintf(stderr, "ISOMR_OPENSL_DESTROY obj=%llx\n",
                 static_cast<unsigned long long>((*r)[0]));
    std::fflush(stderr);
    std::shared_ptr<Player> player;
    {
        std::scoped_lock lock(mutex_);
        const auto found = resources_.find((*r)[0]);
        if (shutdown_ || found == resources_.end()) {
            SetError(error, "native OpenSL Destroy object is invalid");
            return false;
        }
        // Reserve native table retention before changing the authoritative
        // registry. The registry drops live interface ownership atomically
        // before any potentially blocking worker stop/join.
        const auto required = retired_tables_.size() + 1 + found->second.interfaces.size();
        if (retired_tables_.capacity() < required)
            retired_tables_.reserve(std::max(required, retired_tables_.capacity() * 2));
        const auto status = armr_sl_handles_remove_v1(handles_.get(), (*r)[0], 1);
        if (status != kSlResultSuccess) {
            SetError(error, status == kSlResultPreconditionsViolated
                ? "native OpenSL Destroy requires child-before-parent ownership"
                : "native OpenSL Destroy registry refused object");
            return false;
        }
        player = found->second.player;
        retired_tables_.push_back(std::move(found->second.object_table));
        for (auto& table : found->second.interfaces)
            retired_tables_.push_back(std::move(table));
        resources_.erase(found);
    }
    StopAndJoinPlayer(player);
    // SLObjectItf::Destroy has a void ABI; leave x0 unchanged.
    return true;
}

bool NativeOpenSl::EngineCreateOutputMix(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    SlResult result = kSlResultSuccess;
    if (r == nullptr || !WriteResultPointer((*r)[1], 0, &result)) {
        if (r != nullptr) (*r)[0] = result;
        return true;
    }
    std::scoped_lock lock(mutex_);
    ArmrSlHandleView engine{};
    result = shutdown_ ? kSlResultParameterInvalid :
        armr_sl_handles_owner_v1(handles_.get(), (*r)[0],
            static_cast<std::uint32_t>(InterfaceKind::kEngine), 1, &engine);
    if (result != kSlResultSuccess) {
        (*r)[0] = result;
        return true;
    }
    std::uint32_t flags = 0;
    result = Negotiate(1, (*r)[2], (*r)[3], (*r)[4], &flags);
    if (result != kSlResultSuccess) {
        (*r)[0] = result;
        return true;
    }
    std::uint64_t output_mix = 0;
    std::string ignored;
    if (!CreateObjectLocked(ObjectKind::kOutputMix, engine.handle, 0, nullptr,
                            *registry_, &output_mix, &ignored)) {
        (*r)[0] = kSlResultMemoryFailure;
        return true;
    }
    if (!address_space_->Write((*r)[1], &output_mix, sizeof(output_mix))) {
        DiscardUnpublishedLocked(output_mix);
        (*r)[0] = kSlResultParameterInvalid;
        return true;
    }
    (*r)[0] = kSlResultSuccess;
    return true;
}

bool NativeOpenSl::EngineCreateAudioPlayer(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    SlResult result = kSlResultSuccess;
    if (r == nullptr || !WriteResultPointer((*r)[1], 0, &result)) {
        if (r != nullptr) (*r)[0] = result;
        return true;
    }
    ArmrSlHandleView engine{};
    {
        std::scoped_lock lock(mutex_);
        result = shutdown_ ? kSlResultParameterInvalid :
            armr_sl_handles_owner_v1(handles_.get(), (*r)[0],
                static_cast<std::uint32_t>(InterfaceKind::kEngine), 1, &engine);
        if (result != kSlResultSuccess) {
            (*r)[0] = result;
            return true;
        }
    }

    PlayerConfiguration config;
    SlDataPointerPair source;
    SlDataPointerPair sink;
    std::array<std::uint32_t, 2> queue_locator{};
    SlOutputMixLocator output_locator;
    if ((*r)[2] == 0 || (*r)[3] == 0 ||
        !address_space_->Read((*r)[2], &source, sizeof(source)) ||
        !address_space_->Read((*r)[3], &sink, sizeof(sink)) ||
        source.locator == 0 || source.format == 0 || sink.locator == 0 ||
        !address_space_->Read(source.locator, queue_locator.data(),
                              sizeof(queue_locator)) ||
        !address_space_->Read(sink.locator, &output_locator,
                              sizeof(output_locator))) {
        (*r)[0] = kSlResultParameterInvalid;
        std::fprintf(stderr, "ISOMR_OPENSL_CREATE reject=3\n"); return true;
    }
    if (output_locator.locator_type != kDataLocatorOutputMix ||
        output_locator.output_mix == 0 || sink.format != 0) {
        (*r)[0] = kSlResultParameterInvalid;
        return true;
    }
    {
        std::scoped_lock lock(mutex_);
        result = shutdown_ ? kSlResultParameterInvalid :
            armr_sl_handles_parent_v1(handles_.get(), engine.handle, output_locator.output_mix);
        if (result != kSlResultSuccess) {
            (*r)[0] = result;
            return true;
        }
    }
    if (queue_locator[0] == kDataLocatorAndroidFd || queue_locator[0] == kDataLocatorUri) {
        MimeFormat mime{};
        if (!address_space_->Read(source.format, &mime, sizeof(mime))) {
            (*r)[0] = kSlResultParameterInvalid; return true;
        }
        std::string type;
        if (mime.type != 1 || (mime.mime && !ReadGuestKey(mime.mime, &type))) {
            (*r)[0] = kSlContentUnsupported; return true;
        }
        ArmrWaveSource media{mime.container, -1, 0, -1, nullptr, 0,
            mime.mime ? reinterpret_cast<const std::uint8_t*>(type.c_str()) : nullptr,
            type.size()};
        std::string uri;
        if (queue_locator[0] == kDataLocatorAndroidFd) {
            FdLocator fd{};
            if (!address_space_->Read(source.locator, &fd, sizeof(fd)) ||
                fd.fd < 0 || fd.offset < 0 || fd.length < -1) {
                (*r)[0] = kSlResultParameterInvalid; return true;
            }
            media.fd=fd.fd; media.offset=fd.offset; media.length=fd.length;
        } else {
            UriLocator locator{};
            if (!address_space_->Read(source.locator, &locator, sizeof(locator)) ||
                !ReadGuestKey(locator.uri, &uri, 16384)) {
                (*r)[0] = kSlResultParameterInvalid; return true;
            }
            media.uri=reinterpret_cast<const std::uint8_t*>(uri.c_str()); media.uri_size=uri.size();
        }
        if (files_) config.wave.reset(armr_wave_open_source_v1(
            files_->get(), &media, &native_vorbis::kApi, &config.wave_info));
        if (!config.wave) { (*r)[0] = kSlContentUnsupported; return true; }
        const auto& w = config.wave_info;
        config.sample_rate_hz = config.host_format.sample_rate = w.sample_rate;
        config.host_format.channels = w.channels;
        config.host_format.container_bits = config.host_format.valid_bits = w.bits;
        config.host_format.big_endian = false;
        config.host_format.kind = w.is_float ? HostAudioSampleKind::kFloat :
              w.bits == 8 ? HostAudioSampleKind::kUnsigned : HostAudioSampleKind::kSigned;
        config.bytes_per_frame = w.channels * (w.bits / 8);
        config.output_mix = output_locator.output_mix;
    } else {
        ArmrSlQueueFormat f{};
        const auto rc = armr_slq_parse_pcm_v1(queue_locator[0],queue_locator[1],
            source.format,address_space_,ReadGuestPcm,&f);
        if (rc != kSlResultSuccess) { (*r)[0] = rc; return true; }
        config.host_format = {f.rate,f.channels,f.container,f.valid_bits,
            static_cast<HostAudioSampleKind>(f.kind), f.big_endian != 0};
        config.sample_rate_hz = f.rate;
        config.bytes_per_frame = f.bytes_per_frame;
        config.queue_capacity = f.slots;
        config.output_mix = output_locator.output_mix;

    }

    const std::uint64_t interface_count = (*r)[4];
    std::uint32_t flags = 0;
    result = Negotiate(config.wave ? 3 : 2, interface_count, (*r)[5], (*r)[6], &flags);
    if (result != kSlResultSuccess) { (*r)[0] = result; return true; }
    config.queue_requested = (flags & 1) != 0;
    config.configuration_requested = (flags & 2) != 0;
    config.volume_requested = (flags & 4) != 0;
    config.volume_required = (flags & 8) != 0;
    config.seek_requested = (flags & 16) != 0;
    std::fprintf(stderr,
                 "ISOMR_OPENSL_PLAYER icount=%llu queue_req=%d cfg_req=%d "
                 "qloc0=%x qcap=%llu ch=%llu rate=%u bpf=%llu\n",
                 static_cast<unsigned long long>(interface_count),
                 config.queue_requested ? 1 : 0,
                 config.configuration_requested ? 1 : 0,
                 queue_locator[0],
                 static_cast<unsigned long long>(config.queue_capacity),
                 static_cast<unsigned long long>(config.host_format.channels),
                 static_cast<unsigned>(config.sample_rate_hz),
                 static_cast<unsigned long long>(config.bytes_per_frame));
    std::fflush(stderr);

    TracePlayerOpen("allocate-player");
    std::shared_ptr<Player> player;
    try {
        player = std::make_shared<Player>();
    } catch (...) {
        (*r)[0] = kSlResultMemoryFailure;
        std::fprintf(stderr, "ISOMR_OPENSL_CREATE reject=10\n"); return true;
    }
    player->source_channels = config.host_format.channels;
    player->seek_requested = config.seek_requested;
    player->queue_requested = config.queue_requested;
    player->configuration_requested = config.configuration_requested;
    {
        std::string sink_error;
        TracePlayerOpen("open-host-source");
        player->sink = OpenHostAudioSource(config.host_format, &sink_error);
        TracePlayerOpen(player->sink ? "source-available" : "source-unavailable");
        const ArmrWaveSink endpoint{
                player->sink.get(),
                [](void* s, const std::uint8_t* p, std::size_t n) noexcept -> std::int32_t {
                    return static_cast<std::int32_t>(static_cast<HostAudioSource*>(s)->Write(p,n,0));
                },
                [](void* s, std::int32_t v) noexcept {static_cast<HostAudioSource*>(s)->SetPlaying(v != 0);},
                [](void* s) noexcept {static_cast<HostAudioSource*>(s)->Clear();},
                [](void* s) noexcept {return static_cast<HostAudioSource*>(s)->PlayedFrames();},
                [](void* s) noexcept -> std::int32_t {return static_cast<HostAudioSource*>(s)->DeviceLost();}
        };
        if (config.wave) {
            if (!player->sink || !player->sink->HasLossReport()) { (*r)[0] = kSlResourceLost; return true; }
            player->media.reset(armr_wave_play_open_v1(config.wave.get(), &endpoint));
            if (!player->media) { (*r)[0] = kSlResourceLost; return true; }
        } else {
            TracePlayerOpen("create-queue");
            player->queue.reset(armr_slq_open_v1(config.sample_rate_hz, config.bytes_per_frame,
                config.queue_capacity, player->sink ? &endpoint : nullptr));
            if (!player->queue) { (*r)[0] = kSlResultMemoryFailure; return true; }
            TracePlayerOpen("queue-ready");
        }
        player->volume_requested = config.volume_requested &&
            (!player->sink || player->sink->HasVolumeControl());
        if (config.volume_required && !player->volume_requested) {
            (*r)[0] = kSlResultFeatureUnsupported;
            return true;
        }
        // Creation is concurrent across apps/players. Reserve up to eight
        // diagnostics without racing on a mutable process-wide integer.
        static std::atomic<unsigned> sink_logs{0};
        unsigned logged = sink_logs.load(std::memory_order_relaxed);
        while (logged < 8 && !sink_logs.compare_exchange_weak(
                   logged, logged + 1, std::memory_order_relaxed)) {}
        TracePlayerOpen("report-output");
        if (logged < 8) {
            if (player->sink) {
                std::fprintf(stderr,
                             "ISOMR_OPENSL_SINK output=host device=%s\n",
                             HostAudioDeviceInfo().c_str());
            } else {
                std::fprintf(stderr,
                             "ISOMR_OPENSL_SINK output=silent reason=%s\n",
                             sink_error.c_str());
            }
            std::fflush(stderr);
        }
    }
    TracePlayerOpen("register-player");
    std::uint64_t player_object = 0;
    {
        std::scoped_lock lock(mutex_);
        ArmrSlHandleView current{};
        result = shutdown_ ? kSlResultParameterInvalid :
            armr_sl_handles_owner_v1(handles_.get(), (*r)[0],
                static_cast<std::uint32_t>(InterfaceKind::kEngine), 1, &current);
        if (result != kSlResultSuccess) {
            (*r)[0] = result;
            return true;
        }
        result = armr_sl_handles_parent_v1(handles_.get(), current.handle, config.output_mix);
        if (result != kSlResultSuccess) {
            (*r)[0] = result;
            return true;
        }
        std::string ignored;
        if (!CreateObjectLocked(ObjectKind::kAudioPlayer, current.handle, config.output_mix, player,
                                *registry_, &player_object, &ignored)) {
            (*r)[0] = kSlResultMemoryFailure;
            return true;
        }
        // Queue feeding needs a worker immediately. File-backed players
        // already have a Rust feeder; only register a guest worker on demand.
        if (!player->media) {
            TracePlayerOpen("start-worker");
            const std::lock_guard player_lock(player->mutex);
            if (!StartWorkerLocked(player)) {
                DiscardUnpublishedLocked(player_object);
                (*r)[0] = kSlResultMemoryFailure;
                return true;
            }
        }
    }
    TracePlayerOpen("publish-player");
    if (!address_space_->Write((*r)[1], &player_object,
                               sizeof(player_object))) {
        StopAndJoinPlayer(player);
        std::scoped_lock lock(mutex_);
        DiscardUnpublishedLocked(player_object);
        (*r)[0] = kSlResultParameterInvalid;
        std::fprintf(stderr, "ISOMR_OPENSL_CREATE reject=15\n"); return true;
    }
    (*r)[0] = kSlResultSuccess;
        std::fprintf(stderr, "ISOMR_OPENSL_CREATE reject=16\n"); return true;
}

std::shared_ptr<NativeOpenSl::Player> NativeOpenSl::FindPlayerForInterface(
    std::uint64_t handle, InterfaceKind kind, bool require_realized,
    SlResult* result, bool* realized) {
    if (result == nullptr) return {};
    std::scoped_lock lock(mutex_);
    auto* object = FindInterfaceOwnerLocked(handle, kind, require_realized, result, realized);
    if (!object) return {};
    if (!object->player) {
        *result = kSlResultParameterInvalid;
        return {};
    }
    return object->player;
}

bool NativeOpenSl::BufferQueueEnqueue(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    if (r == nullptr) return false;
    SlResult result = kSlResultSuccess;
    const std::shared_ptr<Player> player = FindPlayerForInterface(
        (*r)[0], InterfaceKind::kBufferQueue, true, &result);
    if (!player) { (*r)[0] = result; return true; }
    (*r)[0] = armr_slq_enqueue_v1(player->queue.get(), (*r)[1], (*r)[2], address_space_,ReadGuestPcm);
    return true;
}

bool NativeOpenSl::BufferQueueClear(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    if (r == nullptr) return false;
    SlResult result = kSlResultSuccess;
    const std::shared_ptr<Player> player = FindPlayerForInterface(
        (*r)[0], InterfaceKind::kBufferQueue, true, &result);
    if (!player) {
        (*r)[0] = result;
        return true;
    }
    (*r)[0] = static_cast<SlResult>(-armr_slq_control_v1(player->queue.get(), ARMR_SLQ_CLEAR, 0, 0));
    return true;
}

bool NativeOpenSl::BufferQueueGetState(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    if (r == nullptr) return false;
    SlResult result = kSlResultSuccess;
    const std::shared_ptr<Player> player = FindPlayerForInterface(
        (*r)[0], InterfaceKind::kBufferQueue, true, &result);
    if (!player || (*r)[1] == 0) {
        (*r)[0] = player ? kSlResultParameterInvalid : result;
        return true;
    }
    const auto counts = static_cast<std::uint64_t>(armr_slq_control_v1(player->queue.get(), ARMR_SLQ_COUNTS, 0, 0));
    const std::array<std::uint32_t, 2> state{static_cast<std::uint32_t>(counts),
                                              static_cast<std::uint32_t>(counts >> 32)};
    (*r)[0] = address_space_->Write((*r)[1], state.data(), sizeof(state))
                  ? kSlResultSuccess
                  : kSlResultParameterInvalid;
    return true;
}

bool NativeOpenSl::BufferQueueRegisterCallback(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    if (r == nullptr) return false;
    SlResult result = kSlResultSuccess;
    const std::shared_ptr<Player> player = FindPlayerForInterface(
        (*r)[0], InterfaceKind::kBufferQueue, true, &result);
    if (!player) {
        (*r)[0] = result;
        return true;
    }
    (*r)[0] = static_cast<SlResult>(-armr_slq_control_v1(
        player->queue.get(), ARMR_SLQ_CALLBACK, (*r)[1], (*r)[2]));
    return true;
}

bool NativeOpenSl::PlaySetState(Aarch64ImportRegistry::Registers* r,
                                std::string*) {
    if (r == nullptr) return false;
    SlResult result = kSlResultSuccess;
    const std::shared_ptr<Player> player = FindPlayerForInterface(
        (*r)[0], InterfaceKind::kPlay, true, &result);
    const std::uint32_t state = static_cast<std::uint32_t>((*r)[1]);
    if (!player) {
        (*r)[0] = result;
        return true;
    }
    {
        const std::lock_guard lock(player->mutex);
        if (player->stop || !player->worker_error.empty()) {
            (*r)[0] = kSlResultInternalError;
            return true;
        }
        if (player->media) {
            const auto rc = armr_wave_play_command_v1(player->media.get(), ARMR_WAVE_SET_STATE, state);
            (*r)[0] = static_cast<SlResult>(-rc);
            return true;
        }
        (*r)[0] = static_cast<SlResult>(-armr_slq_control_v1(player->queue.get(), ARMR_SLQ_SET_MODE, state, 0));
    }
    return true;
}

bool NativeOpenSl::PlayGetScalar(Aarch64ImportRegistry::Registers* r,
                                    std::uint32_t media_op, std::uint32_t queue_op) {
    if (!r) return false;
    SlResult result = kSlResultSuccess;
    const auto player = FindPlayerForInterface((*r)[0], InterfaceKind::kPlay, true, &result);
    if (!player || !(*r)[1]) {
        (*r)[0] = player ? kSlResultParameterInvalid : result;
        return true;
    }
    std::int64_t value=0;
    {
        const std::lock_guard lock(player->mutex);
        if (player->stop || !player->worker_error.empty()) {
            (*r)[0]=kSlResourceLost;
            return true;
        }
        if (player->media)
            value=armr_wave_play_command_v1(player->media.get(), media_op, 0);
        else if (media_op==ARMR_WAVE_DURATION)
            value=UINT32_MAX; // Queue has no fixed media duration.
        else
            value=armr_slq_control_v1(player->queue.get(), queue_op, 0, 0);
    }
    if (value<0) {
        (*r)[0]=static_cast<SlResult>(-value);
        return true;
    }
    if (static_cast<std::uint64_t>(value)>UINT32_MAX) {
        (*r)[0]=kSlResultInternalError;
        return true;
    }
    const auto scalar=static_cast<std::uint32_t>(value);
    (*r)[0]=address_space_->Write((*r)[1], &scalar, sizeof(scalar))
        ? kSlResultSuccess : kSlResultParameterInvalid;
    return true;
}

bool NativeOpenSl::PlayGetState(Aarch64ImportRegistry::Registers* r, std::string*) {
    return PlayGetScalar(r, ARMR_WAVE_GET_STATE, ARMR_SLQ_GET_MODE);
}
bool NativeOpenSl::PlayGetPosition(Aarch64ImportRegistry::Registers* r, std::string*) {
    return PlayGetScalar(r, ARMR_WAVE_POSITION, ARMR_SLQ_POSITION_MS);
}
bool NativeOpenSl::PlayGetDuration(Aarch64ImportRegistry::Registers* r, std::string*) {
    return PlayGetScalar(r, ARMR_WAVE_DURATION, 0);
}

bool NativeOpenSl::SeekMethod(std::size_t slot, Aarch64ImportRegistry::Registers* r) {
    if (!r) return false;
    SlResult result = kSlResultSuccess;
    const auto p = FindPlayerForInterface((*r)[0], InterfaceKind::kSeek, true, &result);
    if (!p) { (*r)[0]=result; return true; }
    const std::lock_guard lock(p->mutex);
    if (!p->media) { (*r)[0]=kSlResourceLost; return true; }
    std::array<std::uint32_t,3> values{};
    if (slot==2) {
        for (std::size_t j=0;j<values.size();++j) {
            if (!address_space_->IsWritableRange((*r)[j+1],sizeof(values[j]))) {
                (*r)[0]=kSlResultParameterInvalid;
                return true;
            }
        }
    }
    const auto rc=armr_wave_play_seek_v1(p->media.get(),static_cast<std::uint32_t>(slot),
        static_cast<std::uint32_t>((*r)[1]),static_cast<std::uint32_t>((*r)[2]),
        static_cast<std::uint32_t>((*r)[3]),values.data());
    if (rc!=0) {
        (*r)[0]=static_cast<SlResult>(-rc);
        return true;
    }
    if (slot==2) {
        for (std::size_t j=0;j<values.size();++j) {
            if (!address_space_->Write((*r)[j+1],&values[j],sizeof(values[j]))) {
                (*r)[0]=kSlResultParameterInvalid;
                return true;
            }
        }
    }
    (*r)[0]=kSlResultSuccess;
    return true;
}

bool NativeOpenSl::PlayEventsMethod(std::size_t slot, Aarch64ImportRegistry::Registers* r) {
    if (!r) return false;
    SlResult result = kSlResultSuccess;
    auto player = FindPlayerForInterface((*r)[0], InterfaceKind::kPlay, true, &result);
    if (!player) { (*r)[0] = result; return true; }
    // A retained player alone does not prove it is still a registered object.
    // Worker admission must be atomic against destruction and global shutdown.
    const std::lock_guard runtime_lock(mutex_);
    const auto* owner = FindInterfaceOwnerLocked((*r)[0], InterfaceKind::kPlay, true, &result);
    const std::lock_guard player_lock(player->mutex);
    if (shutdown_ || !owner || owner->player != player || player->stop) {
        (*r)[0] = kSlResultPreconditionsViolated;
        return true;
    }
    if (!player->media) { (*r)[0] = kSlResultFeatureUnsupported; return true; }
    auto* media = player->media.get();
    if (slot == 0) {
        const auto function = (*r)[1];
        if ((function & 3) != 0) {
            (*r)[0] = kSlResultParameterInvalid; return true;
        }
        if (function && !StartWorkerLocked(player)) {
            (*r)[0] = kSlResultMemoryFailure; return true;
        }
        (*r)[0] = static_cast<SlResult>(-armr_wave_play_callback_v1(media, function, (*r)[2]));
    } else {
        constexpr std::array<std::uint32_t, 8> commands{
            0, ARMR_WAVE_SET_EVENTS, ARMR_WAVE_GET_EVENTS,
            ARMR_WAVE_SET_MARKER, ARMR_WAVE_CLEAR_MARKER, ARMR_WAVE_GET_MARKER,
            ARMR_WAVE_SET_PERIOD, ARMR_WAVE_GET_PERIOD};
        if (slot>=commands.size()) { (*r)[0]=kSlResultFeatureUnsupported; return true; }
        const bool getter = slot==2 || slot==5 || slot==7;
        if (getter && !(*r)[1]) { (*r)[0]=kSlResultParameterInvalid; return true; }
        const auto value=armr_wave_play_command_v1(media,commands[slot],
            getter ? 0 : static_cast<std::uint32_t>((*r)[1]));
        if (value<0) { (*r)[0]=static_cast<SlResult>(-value); return true; }
        if (!getter) { (*r)[0]=kSlResultSuccess; return true; }
        const auto scalar=static_cast<std::uint32_t>(value);
        (*r)[0]=address_space_->Write((*r)[1],&scalar,sizeof(scalar))
            ? (slot==5 && scalar==UINT32_MAX ? kSlResultPreconditionsViolated : kSlResultSuccess)
            : kSlResultParameterInvalid;
    }
    return true;
}

bool NativeOpenSl::ReadGuestKey(std::uint64_t address,
                                std::string* key, std::uint64_t max) const {
    if (address == 0 || key == nullptr) return false;
    std::uint64_t length = 0;
    std::string ignored;
    if (!address_space_->BoundedStringLength(address, max, &length, &ignored))
        return false;
    key->resize(static_cast<std::size_t>(length));
    return length == 0 ||
           address_space_->Read(address, key->data(), key->size());
}

bool NativeOpenSl::VolumeMethod(std::size_t slot,
                                Aarch64ImportRegistry::Registers* r) {
    if (!r) return false;
    SlResult result = kSlResultSuccess;
    const std::lock_guard runtime_lock(mutex_);
    auto* object = FindInterfaceOwnerLocked((*r)[0], InterfaceKind::kVolume, true, &result);
    if (!object || !object->player) {
        (*r)[0] = object ? kSlResultParameterInvalid : result;
        return true;
    }
    auto& player = *object->player;
    const std::lock_guard player_lock(player.mutex);
    const bool stereo = player.sink && player.sink->HasStereoPositionControl() &&
                        player.source_channels > 0 && player.source_channels <= 2;
    const ArmrSlVolumeRequest request{(*r)[0], (*r)[1], static_cast<std::uint32_t>(slot), stereo ? 1U : 0U};
    ArmrSlControlReply reply{};
    // Rust owns the values and decision. This callback performs only the real
    // native output operation while both native resource locks are held.
    const auto apply = [](void* context, std::uint32_t mode, std::int16_t value, std::uint32_t flag) -> std::int32_t {
        auto& p = *static_cast<Player*>(context);
        if (mode == 0) {
            return !p.sink || (p.queue && armr_slq_control_v1(p.queue.get(), ARMR_SLQ_SINK_FAILED, 0, 0))
                || p.sink->SetVolume(value, flag != 0);
        }
        if (mode == 1) return p.sink && p.sink->SetStereoPosition(flag != 0, value);
        return 0;
    };
    result = armr_sl_handles_volume_v1(handles_.get(), &request, &player, apply, &reply);
    if (result == kSlResultSuccess && reply.width != 0) {
        if (reply.width == 2) {
            const auto value = static_cast<std::uint16_t>(reply.value);
            if (!(*r)[1] || !address_space_->Write((*r)[1], &value, sizeof(value)))
                result = kSlResultParameterInvalid;
        } else if (reply.width == 4) {
            if (!(*r)[1] || !address_space_->Write((*r)[1], &reply.value, sizeof(reply.value)))
                result = kSlResultParameterInvalid;
        } else result = kSlResultInternalError;
    }
    (*r)[0] = result;
    return true;
}

bool NativeOpenSl::ConfigurationSet(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    if (!r) return false;
    std::string key;
    std::uint32_t value = 0;
    if (!(*r)[2] || (*r)[3] != sizeof(value) ||
        !ReadGuestKey((*r)[1], &key) ||
        !address_space_->Read((*r)[2], &value, sizeof(value))) {
        (*r)[0] = kSlResultParameterInvalid;
        return true;
    }
    const std::lock_guard runtime_lock(mutex_);
    (*r)[0] = shutdown_ ? kSlResultParameterInvalid :
        armr_sl_handles_config_v1(handles_.get(), (*r)[0],
            reinterpret_cast<const std::uint8_t*>(key.data()), key.size(), 1, &value);
    return true;
}

bool NativeOpenSl::ConfigurationGet(
    Aarch64ImportRegistry::Registers* r, std::string*) {
    if (!r) return false;
    std::string key;
    std::uint32_t available = 0;
    if (!(*r)[2] || !ReadGuestKey((*r)[1], &key) ||
        !address_space_->Read((*r)[2], &available, sizeof(available))) {
        (*r)[0] = kSlResultParameterInvalid;
        return true;
    }
    const std::lock_guard runtime_lock(mutex_);
    std::uint32_t value = 0;
    const auto result = shutdown_ ? kSlResultParameterInvalid :
        armr_sl_handles_config_v1(handles_.get(), (*r)[0],
            reinterpret_cast<const std::uint8_t*>(key.data()), key.size(), 0, &value);
    if (result != kSlResultSuccess) {
        (*r)[0] = result;
        return true;
    }
    const std::uint32_t required = sizeof(value);
    if (!address_space_->Write((*r)[2], &required, sizeof(required))) {
        (*r)[0] = kSlResultParameterInvalid;
    } else if (available < required) {
        (*r)[0] = kSlResultBufferInsufficient;
    } else if (!(*r)[3] || !address_space_->Write((*r)[3], &value, sizeof(value))) {
        (*r)[0] = kSlResultParameterInvalid;
    } else {
        (*r)[0] = kSlResultSuccess;
    }
    return true;
}

void NativeOpenSl::PlayerWorkerMain(
    const std::shared_ptr<Player>& player) noexcept {
    std::string worker_error;
    const bool ok = threads_ != nullptr && threads_->RunManagedGuestLoop(
        [player](const BionicThreads::GuestCall& executor,
                 std::string* error) {
            for (;;) {
                std::array<std::uint64_t, 3> completion{};
                const bool media = player->media != nullptr;
                const auto ready = media
                    ? armr_wave_play_next_event_v1(player->media.get(), completion.data())
                    : armr_slq_next_v1(player->queue.get(), completion.data());
                if (ready <= 0) return ready == 0;
                const auto [callback, callback_context, event] = completion;
                if (callback != 0) {
                    std::array<std::uint64_t, 8> arguments{};
                    arguments[0] = media ? player->play_handle : player->queue_handle;
                    arguments[1] = callback_context;
                    if (media) arguments[2] = event;
                    std::uint64_t ignored_result = 0;
                    if (!executor(callback, arguments, &ignored_result,
                                  error))
                        return false;
                }
            }
        },
        &worker_error);
    if (!ok) {
        {
            const std::lock_guard lock(player->mutex);
            player->worker_error = worker_error.empty()
                                       ? "managed guest audio callback failed"
                                       : std::move(worker_error);
            player->stop = true;
        }
        if (player->media)
            armr_wave_play_command_v1(player->media.get(), ARMR_WAVE_SHUTDOWN, 0);
        else armr_slq_control_v1(player->queue.get(), ARMR_SLQ_SHUTDOWN, 0, 0);
    }
}

std::size_t NativeOpenSl::object_count() const {
    std::scoped_lock lock(mutex_);
    return armr_sl_handles_count_v1(handles_.get());
}

bool NativeOpenSl::ReleaseIids(std::string* error) {
    while (!iid_allocations_.empty()) {
        const std::uint64_t allocation = iid_allocations_.back();
        if (!heap_->ReleasePinned(allocation, error)) return false;
        iid_allocations_.pop_back();
    }
    return true;
}

bool NativeOpenSl::Shutdown(std::string* error) {
    if (callback_runtime == this) {
        SetError(error, "cannot shut down the runtime from its own OpenSL callback");
        return false;
    }
    std::vector<std::shared_ptr<Player>> players;
    {
        std::scoped_lock lock(mutex_);
        if (shutdown_) {
            SetError(error, "native OpenSL timed-discard is already shut down");
            return false;
        }
        for (const auto& entry : resources_) {
            if (entry.second.player) players.push_back(entry.second.player);
        }
        shutdown_ = true; // No new player/worker may race this snapshot.
    }
    for (const std::shared_ptr<Player>& player : players)
        StopAndJoinPlayer(player);
    std::unique_lock lock(mutex_);
    workers_drained_.wait(lock, [&] { return active_workers_ == 0; });
    armr_sl_handles_clear_v1(handles_.get());
    resources_.clear();
    // Retired object/interface tables were kept alive so stale guest
    // SLObjectItf pointers stay valid mid-session; the process boundary is
    // where they are finally released back to the heap.
    retired_tables_.clear();
    if (!ReleaseIids(error)) return false;
    registry_ = nullptr;
    shutdown_ = true;
    return true;
}

}  // namespace isomr
