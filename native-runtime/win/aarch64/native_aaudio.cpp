#include "native_aaudio.h"
#include "guest_address_space.h"
#include "host_audio.h"
#include "../../../crates/armr-audio-host/include/armr_aaudio.h"

#include <mutex>

namespace isomr {
namespace {
int32_t Read(void* ctx, uint64_t src, uint8_t* dst, size_t n) noexcept {
    try { return static_cast<GuestAddressSpace*>(ctx)->Read(src, dst, n) ? 1 : 0; }
    catch (...) { return 0; }
}
int32_t Write(void* ctx, uint64_t dst, const uint8_t* src, size_t n) noexcept {
    try { return static_cast<GuestAddressSpace*>(ctx)->Write(dst, src, n) ? 1 : 0; }
    catch (...) { return 0; }
}
} // namespace

bool NativeAAudio::Available() noexcept { return HostAAudioApi() != nullptr; }

bool NativeAAudio::RegisterImports(Aarch64ImportRegistry* registry, std::string* error) {
    if (!registry || !memory_ || session_ || closed_.load()) return false;
    api_ = HostAAudioApi();
    if (!api_) return true; // Old, disabled, or absent helper: no AAudio imports.
    session_ = api_->open(); // No device is opened by creating a session.
    if (!session_) {
        if (error) *error = "cannot create AAudio session";
        return false;
    }
    for (std::size_t i = 0; i < api_->count; ++i) {
        const char* name = api_->name(i);
        if (!name || !registry->Register(name,
                [this,i](Aarch64ImportRegistry::Registers* regs, std::string*) {
                    if (!regs) return false;
                    std::shared_lock guard(gate_);
                    if (closed_.load() || !session_) {
                        (*regs)[0] = static_cast<uint64_t>(-892); // AAUDIO_ERROR_INVALID_HANDLE
                        return true;
                    }
                    const ArmrAAudioMemory mem{memory_, Read, Write};
                    (*regs)[0] = static_cast<uint64_t>(
                        api_->dispatch(session_, i, regs->general.data(), &mem));
                    return true;
                }, error)) {
            Shutdown();
            return false;
        }
    }
    return true;
}

void NativeAAudio::Shutdown() noexcept {
    if (closed_.exchange(true)) return;
    // Wake pending writes/state waits before excluding in-flight handlers.
    // Neither a callback nor a guest memory reference survives shutdown.
    {
        std::shared_lock guard(gate_);
        if (session_) api_->cancel(session_);
    }
    std::unique_lock guard(gate_);
    if (session_) api_->close(session_);
    session_ = nullptr;
}
NativeAAudio::~NativeAAudio() noexcept { Shutdown(); }
} // namespace isomr
