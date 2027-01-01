#pragma once
#include <atomic>
#include <cstdint>

namespace isomr::native_import_probe {
inline constexpr std::uint32_t kNoImport = 0;
inline constexpr std::uint32_t kRawSyscall = 0xffffffffu;
// One NativeActivity owner per isolated game child. A watchdog samples this lock-free slot.
static_assert(std::atomic<std::uint32_t>::is_always_lock_free);
inline std::atomic<std::uint32_t> g_current_encoded{kNoImport};
inline thread_local bool tls_owner_active = false;
inline thread_local std::uint64_t tls_imports_seen = 0;

inline constexpr std::uint32_t EncodeImmediate(std::uint32_t immediate) noexcept {
    return immediate == 0 ? kRawSyscall : immediate;
}

inline std::uint32_t SampleEncoded() noexcept {
    return g_current_encoded.load(std::memory_order_relaxed);
}

class OwnerScope {
    bool active_;
    bool previous_owner_active_;
    std::uint32_t previous_encoded_;
    std::uint64_t previous_imports_seen_;
public:
    explicit OwnerScope(bool enabled) noexcept
        : active_(enabled),
          previous_owner_active_(tls_owner_active),
          previous_encoded_(kNoImport),
          previous_imports_seen_(tls_imports_seen) {
        if (!active_) return;
        previous_encoded_ = g_current_encoded.load(std::memory_order_relaxed);
        tls_owner_active = true;
        tls_imports_seen = 0;
        g_current_encoded.store(kNoImport, std::memory_order_relaxed);
    }
    OwnerScope(const OwnerScope&) = delete;
    OwnerScope& operator=(const OwnerScope&) = delete;
    ~OwnerScope() noexcept {
        if (!active_) return;
        g_current_encoded.store(previous_encoded_, std::memory_order_relaxed);
        tls_imports_seen = previous_imports_seen_;
        tls_owner_active = previous_owner_active_;
    }
    std::uint64_t imports_seen() const noexcept {
        return active_ ? tls_imports_seen : 0;
    }
};

class DispatchScope {
    bool armed_;
    std::uint32_t previous_encoded_;
public:
    explicit DispatchScope(std::uint32_t immediate) noexcept
        : armed_(tls_owner_active), previous_encoded_(kNoImport) {
        if (!armed_) return;
        previous_encoded_ = g_current_encoded.load(std::memory_order_relaxed);
        g_current_encoded.store(EncodeImmediate(immediate), std::memory_order_relaxed);
        ++tls_imports_seen;
    }
    DispatchScope(const DispatchScope&) = delete;
    DispatchScope& operator=(const DispatchScope&) = delete;
    ~DispatchScope() noexcept {
        if (armed_) g_current_encoded.store(previous_encoded_, std::memory_order_relaxed);
    }
};
}  // namespace isomr::native_import_probe
