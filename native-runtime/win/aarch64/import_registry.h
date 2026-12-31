#pragma once

#include <array>
#include <memory>
#include "armr_runtime.h"
#include <bit>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

namespace isomr {

std::optional<std::string_view> ActiveAarch64ImportNameForCurrentThread();
std::optional<std::uint64_t>
ActiveAarch64ImportSequenceForCurrentThread();

class Aarch64ImportRegistry {
public:
    struct Registers {
        struct NanosleepRequestedDurationDiagnostic {
            bool capture_enabled = false;
            std::optional<std::uint64_t> result;

            void Publish(std::uint64_t value) noexcept {
                if (capture_enabled) result = value;
            }
            void Reset(bool enabled) noexcept {
                capture_enabled = enabled;
                result.reset();
            }
        };

        std::array<std::uint64_t, 8> general{};
        std::array<std::array<std::uint64_t, 2>, 8> vector{};
        // State which an AAPCS64 non-local return must preserve. Ordinary
        // imports receive and return these values unchanged.
        std::uint64_t platform_register = 0;  // x18
        std::array<std::uint64_t, 12> callee_saved_general{};  // x19-x30
        std::array<std::array<std::uint64_t, 2>, 8>
            callee_saved_vector{};  // v8-v15
        // AAPCS64 arguments beyond x0-x7 begin at the caller's SP. This is
        // dispatch metadata, not a writable general-purpose register.
        std::uint64_t stack_pointer = 0;
        // Set solely by the native execution edge for an actual svc #0,
        // not encoded in guest registers or in the Rust register ABI prefix.
        bool raw_kernel_syscall = false;
        // Value-owned diagnostic channel. Only SVC-category telemetry enables
        // capture for a nanosleep dispatch; rollback snapshots copy it safely.
        NanosleepRequestedDurationDiagnostic
            nanosleep_requested_duration_diagnostic;
        // Native-only delivery capability, never deserialized from guest
        // registers. An actual Android poll callback executes on the same CPU.
        struct FrameCall {
            bool pending = false, completed = false;
            std::uint64_t pc = 0, arg0 = 0, arg1 = 0, return_cell = 0;
            // Only native registration can set runtime/generation. They never
            // come from guest registers, and stay on the CPU until real RET.
            const ArmrRtRuntime* fd_runtime = nullptr;
            std::uint64_t arg2 = 0, fd_generation = 0;
        } frame_call;
        struct NonLocalReturn {
            bool requested = false;
            std::uint64_t program_counter = 0;
            std::uint64_t stack_pointer = 0;
        } non_local_return;

        std::uint64_t& operator[](std::size_t index) {
            return general[index];
        }
        const std::uint64_t& operator[](std::size_t index) const {
            return general[index];
        }
        constexpr std::size_t size() const { return general.size(); }

        void SetFloatResult(float value) {
            vector[0] = {};
            vector[0][0] = std::bit_cast<std::uint32_t>(value);
        }
        void SetDoubleResult(double value) {
            vector[0] = {};
            vector[0][0] = std::bit_cast<std::uint64_t>(value);
        }
    };
    using Handler = std::function<bool(Registers*, std::string*)>;

    explicit Aarch64ImportRegistry(std::uint64_t guest_base,
                                   std::size_t capacity = 4096,
                                   bool dispatch_journal_enabled = true);

    bool Register(std::string name, Handler handler, std::string* error, unsigned pure_fp_inputs = 0);
    unsigned ScalarFpInputs(std::uint32_t n) const { return sealed_ && n && n<=fp_inputs_.size() ? fp_inputs_[n-1] : 0; }
    // Setup-only decorator for an existing callable slot. Resolution/ABI and
    // slot identity stay fixed when the sealed registry is shared by workers.
    using Decorator = std::function<Handler(Handler)>;
    bool DecorateCallable(std::string_view name, const Decorator& wrap, std::string* error);
    // Registers a name whose emitted cell contains host-authored guest code
    // instead of [svc #imm; ret]. Calls that reach the cell never dispatch to
    // the host: the registry still owns the slot mapping and the name stays
    // resolvable, but the handler is a tripwire because dispatch would mean
    // the inline code was bypassed.
    bool RegisterInlineStub(std::string name, std::uint32_t word0,
                            std::uint32_t word1, std::string* error);
    // Registration is single-writer and must complete before Seal(). The
    // registry does not own or dereference data addresses: providers must keep
    // them valid until every sealed reader has stopped and the registry is no
    // longer used. After Seal(), symbol metadata is immutable and const
    // resolution may be used concurrently.
    bool RegisterDataAddress(std::string name, std::uint64_t guest_address,
                             std::string* error);
    bool Seal(std::string* error);
    bool Contains(std::string_view name) const;
    std::optional<std::uint64_t> Resolve(std::string_view name) const;
    std::optional<std::uint64_t> ResolveCallable(
        std::string_view name) const;
    bool ReadCode(std::uint64_t guest_address, void* destination,
                  std::size_t size) const;
    std::optional<std::string_view> NameForImmediate(
        std::uint32_t immediate) const;
    // Maps a guest PC that lands inside an emitted import stub cell back to
    // the registered import name (the cell index, not the SVC immediate).
    std::optional<std::string_view> NameForStubAddress(
        std::uint64_t guest_address) const;
    bool Dispatch(std::uint32_t immediate, Registers* registers,
                  std::string* error) const;
    bool Dispatch(std::string_view name, Registers* registers,
                  std::string* error) const;
    std::optional<std::string_view>
    LastDispatchedNameForCurrentThread() const;
    std::optional<std::string_view>
    LastJniDispatchedNameForCurrentThread() const;
    std::optional<std::string_view>
    LastJniSemanticNoteForCurrentThread() const;
    std::optional<std::uint64_t>
    CurrentDispatchSequenceForCurrentThread() const;
    std::optional<std::uint64_t>
    LastJniDispatchSequenceForCurrentThread() const;
    std::string RecentDispatchedNamesForCurrentThread(
        std::size_t maximum) const;
    std::string RecentJniDispatchedNamesForCurrentThread(
        std::size_t maximum) const;
    std::string RecentJniSemanticNotesForCurrentThread(
        std::size_t maximum) const;
    // Per-thread ring of "jni-call-*"/"jni-*" semantic notes (newest last).
    // Unlike the global semantic ring this is not drowned by other threads'
    // per-frame traffic, so it still names the throwing thread's last calls
    // at an exception log line.
    std::string RecentJniNotesForCurrentThread(
        std::size_t maximum) const;
    std::string RecentSemanticNotesForCurrentThread(
        std::size_t maximum) const;
    std::string RecentDispatchJournal(std::size_t maximum) const;
    // Global (cross-thread) ring of recent "jni-call-*" semantic notes.
    // The per-thread traces above are invisible to other threads; this ring
    // lets a controller inspect what JNI calls a parked guest thread last
    // made (e.g. a void-stub post whose completion the guest awaits).
    std::string RecentGlobalJniCallNotes(std::size_t maximum) const;

    const ArmrRegistry* get() const { return state_.get(); }
    std::uint64_t guest_base() const { return guest_base_; }
    std::size_t code_size() const { return handlers_.size()*8; }
    std::size_t size() const { return handlers_.size(); }
    std::size_t symbol_count() const {
        return armr_registry_count(state_.get());
    }
    bool sealed() const { return sealed_; }
    // Live activity stream for the call viewer: prints one short
    // ISOMR_EV line per guest JNI call, file open/stat, network socket
    // touch, and texture upload. Off by default; the experimental CTR
    // probe enables it for its debugger view.
    void EnableEventStream() { event_stream_enabled_.store(true); }

private:
    std::atomic<bool> event_stream_enabled_{false};
    bool Add(std::uint32_t kind, std::string_view name, std::uint64_t a, std::uint32_t b, std::string* error);
    std::string History(std::uint32_t kind, std::size_t limit) const;
    std::unique_ptr<ArmrRegistry, decltype(&armr_registry_destroy)> state_;
    std::uint64_t guest_base_ = 0;
    bool sealed_ = false;
    std::vector<Handler> handlers_;
    std::vector<std::uint8_t> fp_inputs_;
    std::vector<std::string> ordered_names_;
};

}  // namespace isomr
