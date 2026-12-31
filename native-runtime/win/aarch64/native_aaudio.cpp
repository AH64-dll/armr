#include "native_aaudio.h"
#include "guest_address_space.h"
#include "host_audio.h"
#include "guest_heap.h"
#include "bionic_threads.h"
#include "../../../crates/armr-runtime/include/armr_native_aaudio.h"
#include <algorithm>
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
        worker_=armr_aaudio_worker_new_v1();
        if (!worker_) {
            if (error) *error="cannot create AAudio callback coordinator";
            Shutdown();
            return false;
        }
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
    if (closed_.load() || !worker_) return false;
    return armr_aaudio_worker_start_v1(worker_,this,[](void* context,const void* cookie) noexcept {
        static_cast<NativeAAudio*>(context)->RunWorker(cookie);
    }) != 0;
}

void NativeAAudio::RunWorker(const void* cookie) noexcept {
    try {
        std::string error;
        (void)threads_->RunManagedGuestLoop(
            [&](const BionicThreads::GuestCall& execute,std::string* why) {
                struct Context {
                    NativeAAudio* owner;
                    const BionicThreads::GuestCall* execute;
                    std::string* error;
                } frame{this,&execute,why};
                const ArmrAAudioPumpHostV1 host{
                    &frame,
                    [](void* ctx,uint64_t last,ArmrAAudioWork* work) noexcept -> int32_t {
                        auto* self=static_cast<Context*>(ctx)->owner;
                        return self->api_->next_callback(self->session_,last,work);
                    },
                    [](void* ctx,const ArmrAAudioWork* work,int64_t result,const uint8_t* bytes,size_t n) noexcept {
                        auto* self=static_cast<Context*>(ctx)->owner;
                        self->api_->finish_callback(self->session_,work,result,bytes,n);
                    },
                    [](void* ctx,size_t n) noexcept -> uint64_t {
                        try { return static_cast<Context*>(ctx)->owner->heap_->AllocatePinned(n); }
                        catch(...) { return 0; }
                    },
                    [](void* ctx,uint64_t p) noexcept {
                        try { (void)static_cast<Context*>(ctx)->owner->heap_->ReleasePinned(p,nullptr); }
                        catch(...) {}
                    },
                    [](void* ctx,uint64_t p,size_t n) noexcept -> int32_t {
                        auto* f=static_cast<Context*>(ctx);
                        try { return f->owner->memory_->Fill(p,0,n,f->error) ? 1 : 0; }
                        catch(...) { return 0; }
                    },
                    [](void* ctx,uint64_t p,uint8_t* dst,size_t n) noexcept -> int32_t {
                        return Read(static_cast<Context*>(ctx)->owner->memory_,p,dst,n);
                    },
                    [](void* ctx,uint64_t fn,const uint64_t* args,uint64_t* out,int32_t error_callback) noexcept -> int32_t {
                        auto* f=static_cast<Context*>(ctx);
                        // Guest getters can re-enter the adapter. Restore the prior
                        // identity after the synchronous call, including on failure.
                        struct Restore {
                            const NativeAAudio* previous; uint64_t stream; bool error;
                            ~Restore() { active_session=previous; active_stream=stream; active_error=error; }
                        } identity{active_session,active_stream,active_error};
                        active_session=f->owner; active_stream=args[0]; active_error=error_callback!=0;
                        std::array<uint64_t,8> registers{};
                        std::copy_n(args,registers.size(),registers.begin());
                        try { return (*f->execute)(fn,registers,out,f->error) ? 1 : 0; }
                        catch(...) { return 0; }
                    }
                };
                armr_aaudio_worker_ready_v1(cookie);
                return armr_aaudio_pump_run_v1(&host)==1;
            },&error);
    } catch (...) {
        // Returning ends the Rust worker and wakes all blocked starters.
    }
}

void NativeAAudio::Shutdown() noexcept {
    if (closed_.exchange(true)) return;
    armr_aaudio_worker_seal_v1(worker_);
    // Wake pending writes/state waits before excluding in-flight handlers.
    // Neither a callback nor a guest memory reference survives shutdown.
    {
        std::shared_lock guard(gate_);
        if (session_) api_->cancel(session_);
    }
    // No exclusive gate while guest callbacks may still be returning from getters.
    armr_aaudio_worker_join_v1(worker_);
    std::unique_lock guard(gate_);
    if (session_) api_->close(session_);
    session_ = nullptr;
    armr_aaudio_worker_free_v1(worker_);
    worker_ = nullptr;
}
NativeAAudio::~NativeAAudio() noexcept { Shutdown(); }
} // namespace isomr
