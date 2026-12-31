#pragma once
#include "import_registry.h"

#include <atomic>
#include <shared_mutex>
#include <mutex>
#include <thread>

struct ArmrAAudioApi;
struct ArmrAAudioSession;
namespace isomr {
class GuestAddressSpace;
class GuestHeap;
class BionicThreads;
// One guest's AAudio import adapter. The Rust audio host owns all handles,
// stream state, PCM decoding/resampling and the process-shared output device.
class NativeAAudio {
public:
    explicit NativeAAudio(GuestAddressSpace* memory, GuestHeap* heap=nullptr, BionicThreads* threads=nullptr)
        : memory_(memory),heap_(heap),threads_(threads) {}
    ~NativeAAudio() noexcept;
    NativeAAudio(const NativeAAudio&) = delete;
    NativeAAudio& operator=(const NativeAAudio&) = delete;
    static bool Available() noexcept;
    bool RegisterImports(Aarch64ImportRegistry*, std::string*);
    void Shutdown() noexcept;
private:
    bool EnsureWorker() noexcept;
    GuestAddressSpace* memory_;
    GuestHeap* heap_;
    BionicThreads* threads_;
    std::mutex worker_lock_;
    std::thread worker_;
    bool callbacks_=false;
    std::atomic<bool> worker_failed_=false;
    const ArmrAAudioApi* api_ = nullptr;
    ArmrAAudioSession* session_ = nullptr;
    std::shared_mutex gate_;
    std::atomic<bool> closed_ = false;
};
} // namespace isomr
