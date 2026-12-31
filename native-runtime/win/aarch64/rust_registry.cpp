#include <charconv>
#include <thread>
#include <utility>

#include "import_registry.h"

namespace isomr {
namespace {
thread_local std::string_view g_active_dispatch_name;
thread_local std::uint64_t g_active_dispatch_sequence = 0;
void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

class ActiveDispatchScope {
public:
    ActiveDispatchScope(std::string_view name, std::uint64_t sequence)
        : previous_name_(g_active_dispatch_name),
          previous_sequence_(g_active_dispatch_sequence) {
        g_active_dispatch_name = name;
        g_active_dispatch_sequence = sequence;
    }
    ~ActiveDispatchScope() {
        g_active_dispatch_name = previous_name_;
        g_active_dispatch_sequence = previous_sequence_;
    }
    ActiveDispatchScope(const ActiveDispatchScope&) = delete;
    ActiveDispatchScope& operator=(const ActiveDispatchScope&) = delete;

private:
    std::string_view previous_name_;
    std::uint64_t previous_sequence_ = 0;
};

std::string Hex(std::uint64_t value) {
    std::array<char, 16> digits{};
    const auto result =
        std::to_chars(digits.data(), digits.data() + digits.size(), value, 16);
    return result.ec == std::errc{}
               ? "0x" + std::string(digits.data(), result.ptr)
               : "invalid";
}

}  // namespace

std::optional<std::string_view> ActiveAarch64ImportNameForCurrentThread() {
    return g_active_dispatch_name.empty()
               ? std::nullopt
               : std::optional<std::string_view>(g_active_dispatch_name);
}

std::optional<std::uint64_t> ActiveAarch64ImportSequenceForCurrentThread() {
    return g_active_dispatch_sequence == 0
               ? std::nullopt
               : std::optional<std::uint64_t>(g_active_dispatch_sequence);
}

Aarch64ImportRegistry::Aarch64ImportRegistry(std::uint64_t base,
                                             std::size_t capacity, bool journal)
    : state_(armr_registry_create(base, capacity, journal),
             armr_registry_destroy),
      guest_base_(base) {
    if (!state_) throw std::bad_alloc();
}

bool Aarch64ImportRegistry::Add(std::uint32_t kind, std::string_view name,
                                std::uint64_t a, std::uint32_t b,
                                std::string* error) {
    std::array<char, 1200> message{};
    if (armr_registry_add(state_.get(), kind, name.data(), name.size(), a, b,
                          message.data(), message.size()))
        return true;
    SetError(error, message.data());
    return false;
}

bool Aarch64ImportRegistry::Register(std::string name, Handler handler,
                                     std::string* error, unsigned pure_fp_inputs) {
    if (!handler || pure_fp_inputs>2) {
        SetError(error, "AArch64 import name or handler is invalid");
        return false;
    }
    if (!Add(0, name, 0, 0, error)) return false;
    ordered_names_.push_back(std::move(name));
    handlers_.push_back(std::move(handler));
    fp_inputs_.push_back(static_cast<std::uint8_t>(pure_fp_inputs));
    return true;
}
bool Aarch64ImportRegistry::DecorateCallable(std::string_view name,const Decorator& wrap,std::string* error) {
    if (sealed_ || !wrap) { SetError(error,"cannot decorate sealed or invalid import"); return false; }
    for (std::size_t i=0;i<ordered_names_.size();++i) {
        if (ordered_names_[i]!=name) continue;
        if (i>=handlers_.size() || !handlers_[i]) break;
        auto replacement=wrap(handlers_[i]);
        if (!replacement) break;
        handlers_[i]=std::move(replacement);
        fp_inputs_[i]=0; // A wrapper may need the complete ABI.
        return true;
    }
    SetError(error,"missing callable to decorate: "+std::string(name));
    return false;
}

bool Aarch64ImportRegistry::RegisterInlineStub(std::string name,
                                               std::uint32_t a, std::uint32_t b,
                                               std::string* error) {
    if (!Add(1, name, a, b, error)) return false;
    ordered_names_.push_back(std::move(name));
    fp_inputs_.push_back(0);
    handlers_.push_back([](Registers*, std::string* message) {
        SetError(message, "inline-stub import cell dispatched via SVC");
        return false;
    });
    return true;
}
bool Aarch64ImportRegistry::RegisterDataAddress(std::string name,
                                                std::uint64_t address,
                                                std::string* error) {
    return Add(2, name, address, 0, error);
}
bool Aarch64ImportRegistry::Seal(std::string* error) {
    if (!sealed_) sealed_ = Add(3, {}, 0, 0, error);
    return sealed_;
}
bool Aarch64ImportRegistry::Contains(std::string_view name) const {
    return armr_registry_lookup(state_.get(), name.data(), name.size(), 0,
                                nullptr) != 0;
}
std::optional<std::uint64_t> Aarch64ImportRegistry::Resolve(
    std::string_view name) const {
    std::uint64_t address = 0;
    if (!armr_registry_lookup(state_.get(), name.data(), name.size(), 1,
                              &address))
        return std::nullopt;
    return address;
}
std::optional<std::uint64_t> Aarch64ImportRegistry::ResolveCallable(
    std::string_view name) const {
    std::uint64_t address = 0;
    if (!armr_registry_lookup(state_.get(), name.data(), name.size(), 2,
                              &address))
        return std::nullopt;
    return address;
}
bool Aarch64ImportRegistry::ReadCode(std::uint64_t address, void* out,
                                     std::size_t count) const {
    return armr_registry_read(state_.get(), address,
                              static_cast<std::uint8_t*>(out), count) != 0;
}
std::optional<std::string_view> Aarch64ImportRegistry::NameForImmediate(
    std::uint32_t n) const {
    if (!sealed_ || n == 0 || n > ordered_names_.size()) return std::nullopt;
    return ordered_names_[n - 1];
}
std::optional<std::string_view> Aarch64ImportRegistry::NameForStubAddress(
    std::uint64_t address) const {
    if (address < guest_base_ || address - guest_base_ >= code_size())
        return std::nullopt;
    return NameForImmediate(
        static_cast<std::uint32_t>((address - guest_base_) / 8 + 1));
}
bool Aarch64ImportRegistry::Dispatch(std::uint32_t immediate,
                                     Registers* registers,
                                     std::string* error) const {
    if (!registers || !NameForImmediate(immediate)) {
        SetError(error, "AArch64 import dispatch identifier is invalid");
        return false;
    }
    const auto thread =
        std::hash<std::thread::id>{}(std::this_thread::get_id());
    const auto seq = armr_registry_begin(
        state_.get(), immediate, thread,
        reinterpret_cast<const ArmrRtRegisters*>(registers));
    if (!seq) {
        SetError(error, "AArch64 import dispatch could not start");
        return false;
    }
    const auto& import_name = ordered_names_[immediate - 1];
    const ActiveDispatchScope active(import_name, seq);
    const std::array<std::uint64_t, 3> input{(*registers)[0], (*registers)[1],
                                             (*registers)[2]};
    std::string detail;
    const bool handled = handlers_[immediate - 1](registers, &detail);
    armr_registry_finish(state_.get(), seq, immediate, input.data(),
                         registers->callee_saved_general.back(),
                         event_stream_enabled_.load(std::memory_order_relaxed),
                         handled, (*registers)[0], detail.data(),
                         detail.size());
    if (handled) return true;
    const auto recent = History(1, 512);
    const auto recent_jni = History(2, 32);
    const auto recent_notes = History(7, 64);
    const auto recent_jni_notes = History(8, 32);
    const auto recent_semantic_notes = History(5, 128);
    SetError(
        error,
        "AArch64 import " + import_name + " failed: " +
            (detail.empty() ? "handler rejected the call" : detail) +
            " recent=" + recent +
            " recent-jni=" + (recent_jni.empty() ? "none" : recent_jni) +
            " recent-notes=" + (recent_notes.empty() ? "none" : recent_notes) +
            " recent-jni-notes=" +
            (recent_jni_notes.empty() ? "none" : recent_jni_notes) +
            " recent-semantic-notes=" +
            (recent_semantic_notes.empty() ? "none" : recent_semantic_notes) +
            " guest-lr=" + Hex(registers->callee_saved_general.back()));
    return false;
}

bool Aarch64ImportRegistry::Dispatch(std::string_view name,
                                     Registers* registers,
                                     std::string* error) const {
    if (!sealed_) {
        SetError(error, "AArch64 import registry is not sealed");
        return false;
    }

    const auto address = ResolveCallable(name);
    if (!address) {
        SetError(error, Contains(name)
                            ? "AArch64 import symbol is not callable"
                            : "AArch64 import name is not registered");
        return false;
    }
    return Dispatch(
        static_cast<std::uint32_t>((*address - guest_base_) / 8 + 1), registers,
        error);
}
std::string Aarch64ImportRegistry::History(std::uint32_t kind,
                                           std::size_t limit) const {
    std::string text;
    armr_registry_recent(
        state_.get(), kind, limit,
        [](void* out, const char* p, std::size_t size) {
            try {
                static_cast<std::string*>(out)->assign(p, size);
            } catch (...) {
                static_cast<std::string*>(out)->clear();
            }
        },
        &text);
    return text;
}
std::optional<std::string_view>
Aarch64ImportRegistry::LastJniSemanticNoteForCurrentThread() const {
    thread_local std::string note;
    note = History(4, 1);
    if (note.empty()) return std::nullopt;
    return note;
}
std::optional<std::uint64_t>
Aarch64ImportRegistry::CurrentDispatchSequenceForCurrentThread() const {
    const auto seq = armr_registry_last(state_.get(), 0);
    if (!seq) return std::nullopt;
    return seq;
}
std::optional<std::uint64_t>
Aarch64ImportRegistry::LastJniDispatchSequenceForCurrentThread() const {
    const auto seq = armr_registry_last(state_.get(), 1);
    if (!seq) return std::nullopt;
    return seq;
}
std::optional<std::string_view>
Aarch64ImportRegistry::LastDispatchedNameForCurrentThread() const {
    return NameForImmediate(
        static_cast<std::uint32_t>(armr_registry_last(state_.get(), 2)));
}
std::optional<std::string_view>
Aarch64ImportRegistry::LastJniDispatchedNameForCurrentThread() const {
    return NameForImmediate(
        static_cast<std::uint32_t>(armr_registry_last(state_.get(), 3)));
}
std::string Aarch64ImportRegistry::RecentDispatchJournal(std::size_t n) const {
    return History(0, n);
}
std::string Aarch64ImportRegistry::RecentDispatchedNamesForCurrentThread(
    std::size_t n) const {
    return History(1, n);
}
std::string Aarch64ImportRegistry::RecentJniDispatchedNamesForCurrentThread(
    std::size_t n) const {
    return History(2, n);
}
std::string Aarch64ImportRegistry::RecentJniSemanticNotesForCurrentThread(
    std::size_t n) const {
    return History(3, n);
}
std::string Aarch64ImportRegistry::RecentJniNotesForCurrentThread(
    std::size_t n) const {
    return History(4, n);
}
std::string Aarch64ImportRegistry::RecentSemanticNotesForCurrentThread(
    std::size_t n) const {
    return History(5, n);
}
std::string Aarch64ImportRegistry::RecentGlobalJniCallNotes(
    std::size_t n) const {
    return History(6, n);
}
}  // namespace isomr
