#pragma once

#include "guest_function_table.h"
#include "armr_opensl_handles.h"
#include "import_registry.h"

#include <condition_variable>
#include <cstdint>
#include <memory>
#include <mutex>
#include <string>
#include <unordered_map>
#include <vector>

namespace isomr {

class BionicThreads;
class BionicFileSystem;
class GuestAddressSpace;
class GuestHeap;

enum class NativeOpenSlMode : std::uint8_t {
    kDisabled,
    // Oboe-compatible, wall-clock-paced discard output. It exercises the
    // guest audio callback without publishing samples to a Windows sink.
    kTimedDiscard,
};

using SlResult = std::uint32_t;
inline constexpr SlResult kSlResultSuccess = 0;
inline constexpr SlResult kSlResultPreconditionsViolated = 1;
inline constexpr SlResult kSlResultParameterInvalid = 2;
inline constexpr SlResult kSlResultMemoryFailure = 3;
inline constexpr SlResult kSlResultBufferInsufficient = 7;
inline constexpr SlResult kSlResultFeatureUnsupported = 12;
inline constexpr SlResult kSlResultInternalError = 13;

class NativeOpenSl {
public:
    NativeOpenSl(GuestHeap* heap, GuestAddressSpace* address_space,
                 NativeOpenSlMode mode, BionicThreads* threads = nullptr,
                 BionicFileSystem* files = nullptr);
    ~NativeOpenSl() noexcept;

    bool RegisterImports(Aarch64ImportRegistry* registry,
                         std::string* error);
    bool Shutdown(std::string* error);

    NativeOpenSlMode mode() const { return mode_; }
    std::size_t object_count() const;

private:
    enum class ObjectKind : std::uint8_t {
        kEngine,
        kOutputMix,
        kAudioPlayer,
    };
    enum class InterfaceKind : std::uint8_t {
        kEngine,
        kPlay,
        kBufferQueue,
        kConfiguration,
        kVolume,
        kSeek,
    };
    struct Player;
    struct ObjectResources {
        std::unique_ptr<GuestFunctionTable> object_table;
        std::vector<std::unique_ptr<GuestFunctionTable>> interfaces;
        std::shared_ptr<Player> player;
    };

    SlResult Negotiate(std::uint32_t target, std::uint64_t count, std::uint64_t ids,
                       std::uint64_t required, std::uint32_t* flags) const;
    ObjectResources* FindInterfaceOwnerLocked(std::uint64_t handle, InterfaceKind kind,
                                               bool require_realized, SlResult* result,
                                               bool* realized = nullptr);
    void DiscardUnpublishedLocked(std::uint64_t object);
    bool CreateObjectLocked(ObjectKind kind, std::uint64_t engine, std::uint64_t mix,
                            std::shared_ptr<Player> player,
                            const Aarch64ImportRegistry& registry,
                            std::uint64_t* address, std::string* error);
    bool RegisterHandler(Aarch64ImportRegistry* registry, std::string name,
                         bool (NativeOpenSl::*handler)(
                             Aarch64ImportRegistry::Registers*,
                             std::string*),
                         std::string* error);
    bool RegisterIids(Aarch64ImportRegistry* registry, std::string* error);
    bool ReleaseIids(std::string* error);
    bool SlCreateEngine(Aarch64ImportRegistry::Registers*, std::string*);
    bool ObjectGetState(Aarch64ImportRegistry::Registers*, std::string*);
    bool ObjectRealize(Aarch64ImportRegistry::Registers*, std::string*);
    bool ObjectGetInterface(Aarch64ImportRegistry::Registers*, std::string*);
    bool ObjectDestroy(Aarch64ImportRegistry::Registers*, std::string*);
    bool EngineCreateOutputMix(Aarch64ImportRegistry::Registers*,
                               std::string*);
    bool EngineCreateAudioPlayer(Aarch64ImportRegistry::Registers*,
                                 std::string*);
    bool BufferQueueEnqueue(Aarch64ImportRegistry::Registers*, std::string*);
    bool BufferQueueClear(Aarch64ImportRegistry::Registers*, std::string*);
    bool BufferQueueGetState(Aarch64ImportRegistry::Registers*, std::string*);
    bool BufferQueueRegisterCallback(Aarch64ImportRegistry::Registers*,
                                     std::string*);
    bool PlaySetState(Aarch64ImportRegistry::Registers*, std::string*);
    bool PlayGetScalar(Aarch64ImportRegistry::Registers*, std::uint32_t media_op,
                       std::uint32_t queue_op);
    bool PlayGetState(Aarch64ImportRegistry::Registers*, std::string*);
    bool PlayGetPosition(Aarch64ImportRegistry::Registers*, std::string*);
    bool PlayGetDuration(Aarch64ImportRegistry::Registers*, std::string*);
    bool PlayEventsMethod(std::size_t slot, Aarch64ImportRegistry::Registers*);
    bool StartWorkerLocked(const std::shared_ptr<Player>& player);
    bool SeekMethod(std::size_t slot, Aarch64ImportRegistry::Registers*);
    bool VolumeMethod(std::size_t slot, Aarch64ImportRegistry::Registers*);
    bool ConfigurationSet(Aarch64ImportRegistry::Registers*, std::string*);
    bool ConfigurationGet(Aarch64ImportRegistry::Registers*, std::string*);
    bool WriteResultPointer(std::uint64_t output, std::uint64_t value,
                            SlResult* result) const;
    std::shared_ptr<Player> FindPlayerForInterface(
        std::uint64_t handle, InterfaceKind kind, bool require_realized,
        SlResult* result, bool* realized = nullptr);
    bool ReadGuestKey(std::uint64_t address, std::string* key,
                      std::uint64_t max = 64) const;
    void PlayerWorkerMain(const std::shared_ptr<Player>& player) noexcept;
    void StopAndJoinPlayer(const std::shared_ptr<Player>& player) noexcept;

    GuestHeap* heap_ = nullptr;
    GuestAddressSpace* address_space_ = nullptr;
    NativeOpenSlMode mode_ = NativeOpenSlMode::kDisabled;
    BionicThreads* threads_ = nullptr;
    BionicFileSystem* files_ = nullptr;
    Aarch64ImportRegistry* registry_ = nullptr;
    mutable std::mutex mutex_;
    std::condition_variable workers_drained_;
    std::size_t active_workers_ = 0;
    // Rust is authoritative for handle/type/realize/parent identity. Native
    // resources retain only real guest table allocations and player endpoints.
    std::unique_ptr<ArmrSlHandles, decltype(&armr_sl_handles_destroy_v1)> handles_;
    std::unordered_map<std::uint64_t, ObjectResources> resources_;
    std::vector<std::uint64_t> iid_allocations_;
    // Destroyed SL objects keep their function tables alive here: engines
    // legitimately hold SLObjectItf/interface pointers across Destroy and
    // dereference them through the object's heap table, so freeing the
    // tables turns any late touch into a host-side use-after-free.
    std::vector<std::unique_ptr<GuestFunctionTable>> retired_tables_;
    bool shutdown_ = false;
};

}  // namespace isomr
