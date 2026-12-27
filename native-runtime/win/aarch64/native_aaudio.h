#pragma once
#include "import_registry.h"

#include <atomic>
#include <shared_mutex>

struct ArmrAAudioApi;
struct ArmrAAudioSession;
namespace isomr {
class GuestAddressSpace;
// One guest's AAudio import adapter. The Rust audio host owns all handles,
// stream state, PCM decoding/resampling and the process-shared output device.
class NativeAAudio {
public:
    explicit NativeAAudio(GuestAddressSpace* memory) : memory_(memory) {}
    ~NativeAAudio() noexcept;
    NativeAAudio(const NativeAAudio&) = delete;
    NativeAAudio& operator=(const NativeAAudio&) = delete;
    static bool Available() noexcept;
    bool RegisterImports(Aarch64ImportRegistry*, std::string*);
    void Shutdown() noexcept;
private:
    GuestAddressSpace* memory_;
    const ArmrAAudioApi* api_ = nullptr;
    ArmrAAudioSession* session_ = nullptr;
    std::shared_mutex gate_;
    std::atomic<bool> closed_ = false;
};
} // namespace isomr
