#include "native_aaudio.h"
#include "guest_address_space.h"
#include "host_audio.h"
#include "guest_heap.h"
#include "bionic_threads.h"
#include "../../../crates/armr-runtime/include/armr_native_aaudio.h"
#include <algorithm>
#include <future>
#include <vector>
#include <string_view>
#include "../../../crates/armr-audio-host/include/armr_aaudio.h"

#include <mutex>

namespace isomr {
namespace {
thread_local const NativeAAudio* active_session = nullptr;
thread_local std::uint64_t active_stream = 0;
thread_local bool active_error = false;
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
    callbacks_=heap_ && threads_ && api_->size>=offsetof(ArmrAAudioApi,enable_errors) && api_->enable_callbacks &&
        api_->is_callback && api_->next_callback && api_->finish_callback;
    if (callbacks_) {
        api_->enable_callbacks(session_);
        if(api_->size>=sizeof(ArmrAAudioApi) && api_->enable_errors && api_->builder_needs_monitor)
            api_->enable_errors(session_);
    }
    for (std::size_t i = 0; i < api_->count; ++i) {
        const char* name = api_->name(i);
        const std::string_view op=name?name:"";
        const bool blocked_in_error=op=="AAudioStream_requestStop" || op=="AAudioStream_requestPause" ||
           op=="AAudioStream_close" || op=="AAudioStream_waitForStateChange" || op=="AAudioStream_read" ||
           op=="AAudioStream_write" || op=="AAudioStreamBuilder_openStream";
        if (!name || !registry->Register(name,
                [this,i,blocked_in_error,start=op=="AAudioStream_requestStart",
                 open=op=="AAudioStreamBuilder_openStream",close=op=="AAudioStream_close"](Aarch64ImportRegistry::Registers* regs, std::string*) {
                    if (!regs) return false;
                    std::shared_lock guard(gate_);
                    if (closed_.load() || !session_) {
                        (*regs)[0] = static_cast<uint64_t>(-892); // AAUDIO_ERROR_INVALID_HANDLE
                        return true;
                    }
                    if (active_session==this && active_stream!=0 && (close || (active_error && blocked_in_error))) {
                        // The native API forbids closing a stream from its data
                        // callback. Do not wait for the worker to join itself.
                        (*regs)[0]=static_cast<uint64_t>(-895); return true;
                    }
                    if (start && callbacks_ && api_->is_callback(session_,(*regs)[0]) && !EnsureWorker()) {
                        (*regs)[0]=static_cast<uint64_t>(-889);return true;
                    }
                    const ArmrAAudioMemory mem{memory_, Read, Write};
                    // A stream may disconnect before its first Start. Start
                    // its monitor before opening/publishing the stream handle;
                    // never reread an untrusted caller-owned output slot.
                    if(open && callbacks_ && api_->size>=sizeof(ArmrAAudioApi) &&
                       api_->builder_needs_monitor && api_->builder_needs_monitor(session_,(*regs)[0]) && !EnsureWorker()) {
                        uint64_t zero=0;
                        (*regs)[0]=static_cast<uint64_t>((!(*regs)[1]) ? -886 :
                            (memory_->Write((*regs)[1],&zero,sizeof(zero)) ? -889 : -898));return true;
                    }
                    const auto result=api_->dispatch(session_,i,regs->general.data(),&mem);
                    (*regs)[0]=static_cast<uint64_t>(result);return true;
                }, error)) {
            Shutdown();
            return false;
        }
    }
    return true;
}

bool NativeAAudio::EnsureWorker() noexcept {
    try {
        std::lock_guard guard(worker_lock_);
        if (closed_.load() || worker_failed_.load()) return false;
        if (worker_.joinable()) return true;
        std::promise<bool> started;
        auto ready=started.get_future();
        worker_=std::thread([this,signal=std::move(started)]() mutable {
            bool entered=false; std::string error;
            try {
                const bool ok=threads_->RunManagedGuestLoop(
                    [&](const BionicThreads::GuestCall& execute,std::string* why) {
                        struct Scratch {
                            GuestHeap* heap; uint64_t guest=0; std::vector<uint8_t> bytes;
                            ~Scratch(){if(guest) (void)heap->ReleasePinned(guest,nullptr);}
                        } scratch{heap_,0,{}};
                        entered=true;signal.set_value(true);
                        uint64_t last=0;
                        for (;;) {
                            ArmrAAudioWork work{};
                            const auto rc=api_->next_callback(session_,last,&work);
                            if (rc<=0) return rc==0;
                            last=work.stream;
                            // Complete every acquired ticket, including failures,
                            // so an outside close can never strand its wait.
                            struct Ticket {
                                const ArmrAAudioApi* api; ArmrAAudioSession* s; ArmrAAudioWork work; bool done=false;
                                ~Ticket(){if(!done)api->finish_callback(s,&work,-1,nullptr,0);}
                            } ticket{api_,session_,work};
                            struct Identity {
                                ~Identity(){active_session=nullptr;active_stream=0;active_error=false;}
                            } identity;
                            active_session=this;active_stream=work.stream;active_error=work.frames==0;
                            const auto plan=armr_aaudio_guest_plan_v1(work.stream,work.function,
                                work.user,work.frames,work.bytes);
                            std::array<uint64_t,8> args{};
                            std::copy_n(plan.arguments,4,args.begin());
                            if (plan.kind==ARMR_AAUDIO_CALL_ERROR || plan.kind==ARMR_AAUDIO_IGNORE_ERROR) {
                                if (plan.kind==ARMR_AAUDIO_CALL_ERROR) {
                                    uint64_t unused=0; (void)execute(work.function,args,&unused,why);
                                }
                                api_->finish_callback(session_,&work,0,nullptr,0);ticket.done=true;continue;
                            }
                            if (plan.kind!=ARMR_AAUDIO_CALL_DATA) continue;
                            if (!scratch.guest || scratch.bytes.size()<plan.pcm_bytes) {
                                if(scratch.guest){ (void)heap_->ReleasePinned(scratch.guest,nullptr); scratch.guest=0; }
                                scratch.bytes.resize(plan.pcm_bytes);
                                scratch.guest=heap_->AllocatePinned(plan.pcm_bytes);
                            }
                            if (!scratch.guest || !memory_->Fill(scratch.guest,0,plan.pcm_bytes,why)) continue;
                            args[2]=scratch.guest;
                            uint64_t result=0;
                            if (!execute(work.function,args,&result,why) ||
                                !memory_->Read(scratch.guest,scratch.bytes.data(),plan.pcm_bytes)) continue;
                            api_->finish_callback(session_,&work,static_cast<int32_t>(result),scratch.bytes.data(),plan.pcm_bytes);
                            ticket.done=true;
                        }
                    },&error);
                if(!ok)worker_failed_.store(true);
            } catch(...) {worker_failed_.store(true);}
            if(!entered)signal.set_value(false);
        });
        return ready.get();
    } catch(...) {return false;}
}

void NativeAAudio::Shutdown() noexcept {
    if (closed_.exchange(true)) return;
    // Wake pending writes/state waits before excluding in-flight handlers.
    // Neither a callback nor a guest memory reference survives shutdown.
    {
        std::shared_lock guard(gate_);
        if (session_) api_->cancel(session_);
    }
    // No exclusive gate while guest callbacks may still be returning from getters.
    std::thread joining;
    { std::lock_guard w(worker_lock_); if(worker_.joinable()) joining=std::move(worker_); }
    if(joining.joinable()) joining.join();
    std::unique_lock guard(gate_);
    if (session_) api_->close(session_);
    session_ = nullptr;
}
NativeAAudio::~NativeAAudio() noexcept { Shutdown(); }
} // namespace isomr
