#pragma once
#include "rust_modules.h"

#include <cstddef>
#include <cstdint>
#include <functional>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>

namespace isomr {

class Aarch64ImportRegistry;
class GuestAddressSpace;
class GuestHeap;

class BionicThreadState {
public:
    static constexpr std::size_t kStorageSize = 64;
    static constexpr std::size_t kStackGuardOffset = 5 * sizeof(std::uint64_t);

    explicit BionicThreadState(GuestHeap* heap);

    // Runs after a thread's storage is released from the attachment table so
    // owners of per-thread caches (executors, sessions) can drop entries that
    // pin resources keyed by the detached storage address.
    using DetachObserver = std::function<void(std::uint64_t storage)>;

    bool AttachCurrentThread(std::string* error);
    bool AttachCurrentThreadAt(std::uint64_t storage, std::string* error);
    bool DetachCurrentThread(std::string* error);
    bool DetachCurrentThread(bool release_storage, std::string* error);
    void SetDetachObserver(DetachObserver observer);
    std::optional<std::uint64_t> CurrentErrnoAddress() const;
    std::optional<std::uint32_t> CurrentGuestThreadId() const;
    bool SetGuestThreadNice(std::uint32_t guest_thread_id,
                            int android_nice, std::string* error);
    std::optional<int> GuestThreadNice(
        std::uint32_t guest_thread_id) const;
    bool SetGuestThreadAffinity(std::uint32_t guest_thread_id,
                                std::uintptr_t affinity_mask,
                                std::uintptr_t* previous_mask,
                                std::string* error);
    std::optional<std::uintptr_t> GuestThreadAffinity(
        std::uint32_t guest_thread_id) const;
    bool IsAttachedStorage(std::uint64_t storage) const;
    bool SetCurrentErrno(std::int32_t value, std::string* error);
    bool ReadCurrentErrno(std::int32_t* value, std::string* error) const;
    std::optional<std::uint64_t> stack_guard() const;
    int SetCurrentThreadName(std::string_view name, std::string* error);
    int SetCurrentJavaThreadName(std::string_view name, std::string* error);
    std::optional<std::string> CurrentThreadName() const;

    ArmrThreads* get() const { return state_.get(); }

private:
    std::optional<std::uint64_t> Call(ArmrThreadOp op, std::uint64_t a = 0,
                                      std::uint64_t b = 0, std::string* error = nullptr) const;
    std::unique_ptr<ArmrThreads, decltype(&armr_threads_destroy)> state_;
    RustHost host_;
    std::mutex mutex_;
    DetachObserver detach_observer_;
};

}  // namespace isomr
