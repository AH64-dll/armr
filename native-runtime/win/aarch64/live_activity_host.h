// Thin native adapter for the Rust-owned production native-only Activity route.
#pragma once
#include "armr_live_activity.h"
#include "armr_input_queue.h"
#include "desktop_gamepad.h"
#include "aarch64_profile_runtime.h"
#include "bionic_runtime.h"
#include "game_profile.h"
#include "armr_frame_timing.h"
#include "host_platform.h"
#include "native_import_probe.h"
#include "native_callback_timing.h"

#include <algorithm>
#include <array>
#include <chrono>
#include <condition_variable>
#include <cstdlib>
#include <mutex>
#include <cstdio>
#include <limits>
#include <memory>
#include <string>
#include <string_view>
#include <thread>
#include <vector>

namespace isomr {
namespace activity_host {
using Registers = Aarch64ImportRegistry::Registers;
inline void CancelActivityProcess(BionicRuntime& b) noexcept {
    // Preserve a guest's already-requested exit code (e.g. abort) while
    // waking the actual owner/worker synchronization and input waiters.
    if(!b.threads().process_exit_requested())b.threads().RequestProcessExit(8);
    b.sync().BeginProcessExit();
    armr_input_queue_cancel_v1(b.rust_modules().get());
}
// A real worker-driven Activity can block the owner in a pthread condition
// while its android_main processes a command. An instruction budget alone
// cannot interrupt a blocked native import. Monitor the actual completed
// worker failure and a bounded callback deadline, request cooperative
// process exit first, and keep the isolated game child from hanging forever.
inline bool CallbackTraceEnabled() noexcept {
    static const bool enabled = [] {
        try {return host::Env("ARMR_NATIVE_CALLBACK_TRACE")=="1";}
        catch(...) {return false;}
    }();
    return enabled;
}
inline std::mutex& CallbackTraceMutex() {
    static std::mutex mutex;
    return mutex;
}
inline void TraceCallbackBegin(std::uint64_t generation,std::uint64_t module_offset) noexcept {
    if(!CallbackTraceEnabled())return;
    try {
        const std::lock_guard lock(CallbackTraceMutex());
        std::fprintf(stderr,"ARMR_NATIVE_CALLBACK event=begin gen=%llu module_offset=0x%llx\n",
            static_cast<unsigned long long>(generation),
            static_cast<unsigned long long>(module_offset));
        std::fflush(stderr);
    } catch(...) {}
}
inline void TraceCallbackEnd(std::uint64_t generation,std::uint64_t module_offset,
                             std::uint64_t started_ms,std::uint64_t guest_started_ms,
                             std::uint64_t guest_ended_ms,std::uint64_t owner_ready_ms,
                             std::uint64_t ended_ms,const char* result,std::uint64_t imports_seen) noexcept {
    if(!CallbackTraceEnabled())return;
    try {
        const std::lock_guard lock(CallbackTraceMutex());
        std::fprintf(stderr,"ARMR_NATIVE_CALLBACK event=end gen=%llu module_offset=0x%llx elapsed_ms=%lld result=%s imports_seen=%llu\n",
            static_cast<unsigned long long>(generation),
            static_cast<unsigned long long>(module_offset),
            static_cast<long long>(ElapsedMilliseconds(started_ms,ended_ms)),result,
            static_cast<unsigned long long>(imports_seen));
        std::fprintf(stderr,"ARMR_NATIVE_CALLBACK_TIMING event=end gen=%llu start_tick_ms=%llu guest_start_tick_ms=%llu guest_end_tick_ms=%llu end_tick_ms=%llu clock_ordered=%u\n",
            static_cast<unsigned long long>(generation),static_cast<unsigned long long>(started_ms),
            static_cast<unsigned long long>(guest_started_ms),static_cast<unsigned long long>(guest_ended_ms),
            static_cast<unsigned long long>(ended_ms),
            static_cast<unsigned>(started_ms<=guest_started_ms && guest_started_ms<=guest_ended_ms && guest_ended_ms<=ended_ms));
        // Sample the owner just before it attempts the watch-state lock, to
        // distinguish probe-scope/scheduling delay from mutex acquisition.
        std::fprintf(stderr,"ARMR_NATIVE_CALLBACK_TIMING event=owner-ready gen=%llu tick_ms=%llu\n",
            static_cast<unsigned long long>(generation),
            static_cast<unsigned long long>(owner_ready_ms));
        std::fflush(stderr);
    } catch(...) {}
}
inline void TraceWatchdog(const Aarch64ImportRegistry& imports,std::uint64_t generation,
                          std::int64_t elapsed_ms,const char* reason,std::uint32_t sampled,
                          std::uint64_t started_ms,std::uint64_t sampled_ms) noexcept {
    if(!CallbackTraceEnabled())return;
    try {
        const char* kind="none";
        std::string_view name;
        bool named=false;
        if(sampled==native_import_probe::kRawSyscall) kind="raw_syscall";
        else if(sampled!=native_import_probe::kNoImport) {
            if(const auto resolved=imports.NameForImmediate(sampled)) {
                kind="import"; name=*resolved; named=true;
            } else kind="unresolved_import";
        }
        const std::lock_guard lock(CallbackTraceMutex());
        if(named)
            std::fprintf(stderr,"ARMR_NATIVE_CALLBACK event=watchdog gen=%llu elapsed_ms=%lld reason=%s in_flight=%s name=%.*s\n",
                static_cast<unsigned long long>(generation),
                static_cast<long long>(elapsed_ms),reason,kind,
                static_cast<int>(std::min<std::size_t>(name.size(),192)),name.data());
        else
            std::fprintf(stderr,"ARMR_NATIVE_CALLBACK event=watchdog gen=%llu elapsed_ms=%lld reason=%s in_flight=%s\n",
                static_cast<unsigned long long>(generation),
                static_cast<long long>(elapsed_ms),reason,kind);
        std::fprintf(stderr,"ARMR_NATIVE_CALLBACK_TIMING event=watchdog gen=%llu start_tick_ms=%llu sampled_tick_ms=%llu clock_ordered=%u\n",
            static_cast<unsigned long long>(generation),static_cast<unsigned long long>(started_ms),
            static_cast<unsigned long long>(sampled_ms),static_cast<unsigned>(sampled_ms>=started_ms));
        std::fflush(stderr);
    } catch(...) {}
}
class ActivityWatch {
public:
    struct StartTicket {
        std::uint64_t generation=0;
        std::uint64_t started_tick_ms=0;
    };
    explicit ActivityWatch(BionicRuntime& b) : b_(b), monitor_([this]{monitor();}) {}
    ActivityWatch(const ActivityWatch&)=delete;
    ActivityWatch& operator=(const ActivityWatch&)=delete;
    ~ActivityWatch() {
        {const std::lock_guard lock(mutex_); stopping_=true; active_=false;}
        changed_.notify_all();
        if(monitor_.joinable())monitor_.join();
    }
    bool begin(std::string* error,StartTicket* ticket) {
        const std::lock_guard lock(mutex_);
        if(ticket)*ticket=StartTicket{};
        if(failed_) {if(error)*error=failure_;return false;}
        if(active_ || stopping_ || !ticket || generation_==(std::numeric_limits<std::uint64_t>::max)()) {
            if(error)*error="native Activity overlapping or invalid callback generation";
            return false;
        }
        if(b_.threads().process_exit_requested()) {
            if(error)*error="native Activity guest process exit requested code="+
                std::to_string(b_.threads().process_exit_code());
            return false;
        }
        if(!b_.threads().CheckCompletedWorkerFailure(error))return false;
        active_=true;
        ++generation_;
        const auto started_ms=host::TickMilliseconds();
        started_tick_ms_=started_ms;
        *ticket={generation_,started_ms};
        changed_.notify_all();
        return true;
    }
    bool end(StartTicket ticket,std::string* error,std::uint64_t* ended_ms,
             std::uint64_t* owner_ready_ms) {
        if(owner_ready_ms)*owner_ready_ms=host::TickMilliseconds();
        std::unique_lock lock(mutex_);
        const auto now_ms=host::TickMilliseconds();
        if(ended_ms)*ended_ms=now_ms;
        if(!active_ || generation_!=ticket.generation || started_tick_ms_!=ticket.started_tick_ms) {
            if(error)*error="native Activity stale callback completion";
            return false;
        }
        active_=false;
        changed_.notify_all();
        if(failed_) {if(error)*error=failure_;return false;}
        // If the owner wins the mutex after the absolute deadline before the
        // polling monitor has sampled it, it must still fail, not race into a
        // successful completion. Retain the same exact deadline and exit.
        if(DeadlineReached(ticket.started_tick_ms,now_ms,kCallbackDeadlineMs)) {
            failed_=true;
            const bool reversed=now_ms<ticket.started_tick_ms;
            failure_=reversed?"native Activity callback monotonic clock reversed":
                "native Activity callback wall-clock deadline exceeded";
            if(error)*error=failure_;
            const auto sampled=CallbackTraceEnabled()?native_import_probe::SampleEncoded():native_import_probe::kNoImport;
            lock.unlock();
            TraceWatchdog(b_.imports(),ticket.generation,ElapsedMilliseconds(ticket.started_tick_ms,now_ms),
                reversed?"clock-reversed":"deadline",sampled,ticket.started_tick_ms,now_ms);
            CancelActivityProcess(b_);
            return false;
        }
        return true;
    }
private:
    BionicRuntime& b_;
    std::mutex mutex_;
    std::condition_variable changed_;
    bool stopping_=false,active_=false,failed_=false;
    std::uint64_t generation_=0;
    std::uint64_t started_tick_ms_=0;
    std::string failure_;
    std::thread monitor_;
    void monitor() {
        std::unique_lock lock(mutex_);
        while(!stopping_) {
            changed_.wait(lock,[&]{return stopping_ || active_;});
            if(stopping_)break;
            const auto generation=generation_;
            while(!stopping_ && active_ && generation_==generation) {
                lock.unlock();
                std::string worker_error;
                const bool healthy=b_.threads().CheckCompletedWorkerFailure(&worker_error);
                const bool process_exit=b_.threads().process_exit_requested();
                const int exit_code=b_.threads().process_exit_code();
                lock.lock();
                if(stopping_ || !active_ || generation_!=generation)break;
                const auto now_ms=host::TickMilliseconds();
                const bool clock_reversed=now_ms<started_tick_ms_;
                if(process_exit || !healthy || DeadlineReached(started_tick_ms_,now_ms,kCallbackDeadlineMs)) {
                    failed_=true;
                    const char* trace_reason=process_exit?"process-exit":!healthy?"worker-failure":
                        clock_reversed?"clock-reversed":"deadline";
                    if(process_exit)failure_="native Activity guest process exit requested code="+std::to_string(exit_code);
                    else if(!healthy)failure_="native Activity guest worker failed: "+worker_error;
                    else if(clock_reversed)failure_="native Activity callback monotonic clock reversed";
                    else failure_="native Activity callback wall-clock deadline exceeded";
                    const auto elapsed_ms=ElapsedMilliseconds(started_tick_ms_,now_ms);
                    const auto sampled=CallbackTraceEnabled()?native_import_probe::SampleEncoded():native_import_probe::kNoImport;
                    const auto started_ms=started_tick_ms_;
                    lock.unlock();
                    TraceWatchdog(b_.imports(),generation,elapsed_ms,trace_reason,sampled,started_ms,now_ms);
                    // The failure was latched for this exact active generation while locked.
                    // Never hold the watch mutex while waking guest runtime locks.
                    CancelActivityProcess(b_);
                    const auto cancel_start_ms=host::TickMilliseconds();
                    lock.lock();
                    while(!stopping_ && active_ && generation_==generation) {
                        const auto cancel_now_ms=host::TickMilliseconds();
                        if(DeadlineReached(cancel_start_ms,cancel_now_ms,kCancellationTimeoutMs)) {
                            std::fprintf(stderr,"ARMR_NATIVE_ACTIVITY failure=callback-cancellation-timeout\n");
                            std::fflush(nullptr);
                            std::_Exit(8); // isolated native game child, never success
                        }
                        const auto remaining_ms=RemainingMilliseconds(cancel_start_ms,cancel_now_ms,kCancellationTimeoutMs);
                        PauseCallbackMonitor(lock,remaining_ms,host::SleepMilliseconds);
                    }
                    break;
                }
                const auto wait_now_ms=host::TickMilliseconds();
                const auto wait_ms=RemainingMilliseconds(started_tick_ms_,wait_now_ms,kCallbackDeadlineMs);
                PauseCallbackMonitor(lock,wait_ms,host::SleepMilliseconds);
            }
        }
    }
};
struct Context {
    Aarch64ProfileRuntime* runtime;
    std::string detail;
    std::uint64_t env;
    ActivityWatch* watch;
};
inline std::uint64_t Code(void* raw, std::uint64_t pc) noexcept {
    // The live ELF graph retains loaded images at distinct bases until
    // process shutdown; no mutable-code or arbitrary guest-pointer callback.
    try {
        const auto* ctx = static_cast<Context*>(raw);
        auto located = ctx->runtime->ResolveGuestCodeAddress(pc);
        return located && located->offset <= pc ? pc - located->offset : 0;
    } catch (...) { return 0; }
}
inline int Invoke(void* raw, std::uint64_t pc, const std::uint64_t* data,
                  std::size_t size, std::uint64_t* out) noexcept {
    auto* ctx = static_cast<Context*>(raw);
    try {
        if (!data || !out || size > 8) return 0;
        const auto module_base=Code(raw,pc);
        if (!module_base || pc<module_base) return 0;
        auto* bionic = ctx->runtime->bionic();
        auto& imports = bionic->imports();
        Registers frame{};
        frame[0] = ctx->env;
        frame[1] = 32;
        ctx->detail.clear();
        if (!imports.Dispatch("__isomr_jni_push_local_frame",&frame,&ctx->detail) ||
            static_cast<std::int32_t>(frame[0])!=0)
            return 0;
        std::array<std::uint64_t,8> args{};
        std::copy_n(data,size,args.begin());
        ActivityWatch::StartTicket start{};
        if(!ctx->watch->begin(&ctx->detail,&start))return 0;
        const bool trace=CallbackTraceEnabled();
        if(trace)TraceCallbackBegin(start.generation,pc-module_base);
        bool ok=false;
        std::uint64_t imports_seen=0;
        std::uint64_t guest_started_ms=start.started_tick_ms,guest_ended_ms=start.started_tick_ms;
        try {
            native_import_probe::OwnerScope probe(trace);
            try {
                if(trace)guest_started_ms=host::TickMilliseconds();
                ok=ctx->runtime->Call(pc,args,out,&ctx->detail);
                if(trace)guest_ended_ms=host::TickMilliseconds();
            } catch(...) {
                if(trace)guest_ended_ms=host::TickMilliseconds();
                imports_seen=probe.imports_seen();
                throw;
            }
            imports_seen=probe.imports_seen();
        } catch(...) {
            std::uint64_t ended_ms=0,owner_ready_ms=0;
            ctx->watch->end(start,nullptr,trace?&ended_ms:nullptr,trace?&owner_ready_ms:nullptr);
            if(trace)TraceCallbackEnd(start.generation,pc-module_base,start.started_tick_ms,
                guest_started_ms,guest_ended_ms,owner_ready_ms,ended_ms,"threw",imports_seen);
            throw;
        }
        std::uint64_t ended_ms=0,owner_ready_ms=0;
        const bool callback_healthy=ctx->watch->end(start,&ctx->detail,trace?&ended_ms:nullptr,trace?&owner_ready_ms:nullptr);
        if(trace)TraceCallbackEnd(start.generation,pc-module_base,start.started_tick_ms,
            guest_started_ms,guest_ended_ms,owner_ready_ms,ended_ms,!callback_healthy?"watchdog":ok?"ok":"failed",imports_seen);
        if(bionic->threads().process_exit_requested()) {
            // Never resume guest code or pop JNI scopes after a process exit.
            // Rust accepts this distinct outcome only during final onDestroy.
            if(bionic->threads().process_exit_code()==0 &&
               bionic->threads().CheckCompletedWorkerFailure(nullptr) &&
               !bionic->jni().has_pending_thrown_exception())return -2;
            return 0;
        }
        if(!callback_healthy)return 0;
        // Retain the guest-call error if PopLocalFrame also fails.
        Registers pop{};
        pop[0]=ctx->env;
        std::string cleanup;
        const bool popped=imports.Dispatch("__isomr_jni_pop_local_frame",&pop,&cleanup);
        if (!popped && ctx->detail.empty()) ctx->detail=cleanup;
        if (bionic->jni().has_pending_thrown_exception()) {
            if(ctx->detail.empty())ctx->detail="guest left an unhandled JNI exception";
            return 0;
        }
        return ok && popped ? 1 : 0;
    } catch (...) { return 0; }
}

inline bool GlobalActivity(Context& ctx, std::uint64_t* out) {
    auto* b=ctx.runtime->bionic();
    std::uint64_t local=0;
    if (!b->jni().CreateCompatibilityTypedObjectReference("Landroid/app/NativeActivity;",&local,&ctx.detail)) return false;
    Registers args{};args[0]=ctx.env;args[1]=local;
    const bool ok=b->imports().Dispatch("__isomr_jni_new_global_ref",&args,&ctx.detail);
    std::string cleanup;
    const bool released=b->jni().ReleaseCompatibilityLocalReference(local,&cleanup);
    if(!released && ctx.detail.empty())ctx.detail=cleanup;
    *out=ok ? args[0] : 0;
    return ok && released && *out;
}
inline std::uint64_t ObtainToken(Context& ctx,const char* type,const char* import) {
    auto* b=ctx.runtime->bionic();
    std::uint64_t local=0;
    if(!b->jni().CreateCompatibilityTypedObjectReference(type,&local,&ctx.detail))return 0;
    Registers args{};args[0]=ctx.env;args[1]=local;
    const bool ok=b->imports().Dispatch(import,&args,&ctx.detail);
    std::string cleanup;
    const bool released=b->jni().ReleaseCompatibilityLocalReference(local,&cleanup);
    if(!released && ctx.detail.empty())ctx.detail=cleanup;
    return ok && released ? args[0] : 0;
}
struct GlobalRef {
    Context* ctx;
    std::uint64_t reference=0;
    bool release(std::string* error) noexcept {
        if(!reference)return true;
        try {
            // A cancelled guest worker can still be unwinding. Keep the
            // Activity global live until process teardown on failure.
            if(ctx->runtime->bionic()->threads().process_exit_requested()) {
                reference=0;
                return true;
            }
            Registers args{};args[0]=ctx->env;args[1]=reference;
            const bool ok=ctx->runtime->bionic()->imports().Dispatch("__isomr_jni_delete_global_ref",&args,error);
            if(ok)reference=0;
            return ok;
        } catch(...) {return false;}
    }
    ~GlobalRef(){release(nullptr);}
};

// Map a small, known Win32 virtual-key subset (also normalized by the SDL
// adapter) to Android NDK keycodes. No invented modifier state, scan code,
// text/IME delivery or unsupported key aliases.
inline int AndroidKey(std::uint32_t code) noexcept {
    if (code >= 'A' && code <= 'Z') return 29 + static_cast<int>(code - 'A');
    if (code >= '0' && code <= '9') return 7 + static_cast<int>(code - '0');
    if (code >= 0x70 && code <= 0x7B) return 131 + static_cast<int>(code - 0x70);
    switch (code) {
    case 0x08: return 67; case 0x09: return 61; case 0x0D: return 66;
    case 0x1B: return 111; case 0x20: return 62; case 0x21: return 92;
    case 0x22: return 93; case 0x23: return 123; case 0x24: return 122;
    case 0x25: return 21; case 0x26: return 19; case 0x27: return 22;
    case 0x28: return 20; case 0x2D: return 124; case 0x2E: return 112;
    default: return 0;
    }
}
inline bool Run(Aarch64ProfileRuntime* runtime,const GameProfile& profile,
                std::uint64_t timeout,std::string* error) {
    auto* b=runtime->bionic();
    const auto env=b->jni().CurrentEnvironmentAddress();
    if(!env) {if(error)*error="native activity owner is not attached";return false;}
    ActivityWatch watch(*b);
    Context ctx{runtime,{},*env,&watch};
    GlobalRef clazz{&ctx};
    char reason[768]{};
    const auto fail=[&](const char* stage){
        CancelActivityProcess(*b);
        if(error){
            *error=stage;
            if(reason[0]){*error+=": ";*error+=reason;}
            if(!ctx.detail.empty()){*error+=": ";*error+=ctx.detail;}
        }
        return false;
    };
    const auto entry=runtime->FindRootExport(profile.native_activity_entry);
    if(!entry || !Code(&ctx,*entry))return fail("native activity root entry unavailable");
    if(!GlobalActivity(ctx,&clazz.reference))return fail("native activity Java object unavailable");
    const auto asset=ObtainToken(ctx,"Landroid/content/res/AssetManager;","AAssetManager_fromJava");
    const auto window=ObtainToken(ctx,"Landroid/view/Surface;","ANativeWindow_fromSurface");
    if(!asset || !window)return fail("native activity asset/window capability unavailable");
    auto dimension=[&](const char* name)->std::uint32_t{
        Registers args{};args[0]=window;
        return b->imports().Dispatch(name,&args,&ctx.detail) && args[0] &&
               args[0]<=static_cast<std::uint64_t>((std::numeric_limits<std::int32_t>::max)())
            ? static_cast<std::uint32_t>(args[0]) : 0;
    };
    const auto width=dimension("ANativeWindow_getWidth");
    const auto height=dimension("ANativeWindow_getHeight");
    if(!width||!height)return fail("native activity surface dimensions unavailable");
    if(!b->jni().SetResourceViewport(width,height))return fail("native activity resource viewport unavailable");
    struct ViewportLifetime {
        GuestJni& vm;
        ~ViewportLifetime(){vm.SetResourceViewport(0,0);}
    } viewport_lifetime{b->jni()};
    if(!b->gles().EnableWindowStateEvents(&ctx.detail) ||
       !b->gles().Show(&ctx.detail))return fail("native activity window show/event opt-in failed");
    // Read only before worker creation and after its actual quiescence; the
    // worker's driver presentation counter is not sampled concurrently.
    const auto initial_presents=b->gles().present_count();
    const bool worker_presentation=profile.native_activity_worker_render;
    const bool guest_owner_presentation=profile.native_activity_guest_owner_render;
#ifndef _WIN32
    if(worker_presentation&&!b->gles().EnableWorkerWindow(&ctx.detail))return fail("worker output setup failed");
#endif
    if(guest_owner_presentation&&!b->gles().EnableGuestOwnerEgl(&ctx.detail))
        return fail("native activity owner EGL mode admission failed");
    const ArmrLiveActivityCallbacks callbacks{&ctx,Code,Invoke};
    using Clock=std::chrono::steady_clock;
    using LivePtr=std::unique_ptr<ArmrLiveActivity,decltype(&armr_live_activity_drop_v1)>;
    LivePtr activity(nullptr,armr_live_activity_drop_v1);
    LivePtr retired(nullptr,armr_live_activity_drop_v1);
    bool requested_close=false, requested_finish=false, recreated=false;
    std::size_t recreated_bytes=0;
    std::uint64_t frames=0; bool saw_cpu=false;
    // Logical startup is active; all subsequent host state changes come
    // from the actual event feed through the Rust Activity owner.
    std::uint32_t activity_window_flags=3;
    DesktopGamepad gamepad;
    const auto send_pad=[&](int mode,std::uint64_t when=0){
        ArmrLiveGamepad sample{};
        if(!gamepad.sample(mode!=0,mode==2,sample))return true;
        if(!when)when=b->gles().NextControllerSampleTime();
        return when>0&&when<=static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)())&&
          armr_live_activity_gamepad_v1(activity.get(),&sample,static_cast<std::int64_t>(when),reason,sizeof reason)!=0;
    };
    const auto query_finish=[&](){
        std::uint32_t requested=0;
        if(!armr_live_activity_finish_requested_v1(activity.get(),&requested,reason,sizeof reason))return false;
        requested_finish=requested_finish || requested!=0;
        return true;
    };
    const auto create_current=[&](const std::vector<std::uint8_t>& saved){
        if(!clazz.reference && !GlobalActivity(ctx,&clazz.reference))return false;
        ArmrLiveActivity* raw=nullptr;
        const ArmrLiveActivityInput input{b->jni().vm_address(),*env,clazz.reference,asset,*entry,window,width,height};
        if(!armr_live_activity_open_v3(b->rust_modules().get(),profile.package_name.c_str(),
              input,callbacks,saved.empty()?nullptr:saved.data(),saved.size(),worker_presentation?1u:0u,&raw,reason,sizeof reason))return false;
        activity.reset(raw);gamepad.reset();
        requested_finish=false;
        activity_window_flags=3;
        if(!query_finish())return false;
        // OnCreate/Start may have requested actual async finish before
        // reaching the window. Do not invent a redraw in that phase.
        if(worker_presentation && !requested_finish &&
           !armr_live_activity_worker_redraw_hint_v1(activity.get(),reason,sizeof reason))return false;
        return true;
    };
    const auto drain_worker_input=[&](){
        if(!worker_presentation || !activity)return true;
        // Official glue prioritizes lifecycle pipe commands. Drain any
        // actually queued/issued input before destroying its queue.
        const auto drain_deadline=Clock::now()+std::chrono::milliseconds(250);
        std::size_t outstanding=0;
        do {
            if(!armr_live_activity_pending_input_v1(activity.get(),&outstanding,reason,sizeof reason))return false;
            if(outstanding==0)break;
            if(b->threads().process_exit_requested() || !b->threads().CheckCompletedWorkerFailure(&ctx.detail))return false;
            std::this_thread::sleep_for(std::chrono::milliseconds(2));
        } while(Clock::now()<drain_deadline);
        if(outstanding!=0)std::fprintf(stderr,"ARMR_NATIVE_ACTIVITY input-drain-outstanding=%zu; retiring queue\n",outstanding);
        return true;
    };
    const auto drain_before_inactive=[&](){
        if(worker_presentation)return drain_worker_input();
        std::size_t outstanding=0;
        if(!armr_live_activity_pending_input_v1(activity.get(),&outstanding,reason,sizeof reason))return false;
        // Owner-driven apps consume input in their actual registered redraw.
        if(outstanding && activity_window_flags==3u) {
            if(!armr_live_activity_draw_v1(activity.get(),reason,sizeof reason) ||
               !armr_live_activity_pending_input_v1(activity.get(),&outstanding,reason,sizeof reason))return false;
        }
        if(outstanding)std::fprintf(stderr,"ARMR_NATIVE_ACTIVITY inactive-input-outstanding=%zu\n",outstanding);
        return true;
    };
    const auto close_current=[&](bool final_process){
        if(!armr_live_activity_finish_v2(activity.get(),final_process?1U:0U,reason,sizeof reason))return false;
        // Prove this instance's actual detached guest worker(s) finished
        // before releasing the old global or pinned Activity storage.
        const auto worker_deadline=Clock::now()+std::chrono::seconds(5);
        while(b->threads().thread_count()!=0 || b->threads().active_count()!=0) {
            if((b->threads().process_exit_requested() && (!final_process || b->threads().process_exit_code()!=0)) ||
                !b->threads().CheckCompletedWorkerFailure(&ctx.detail) || Clock::now()>=worker_deadline) {
                if(ctx.detail.empty())ctx.detail="native activity workers did not quiesce after destroy";
                return false;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(2));
        }
        if(!b->threads().CheckCompletedWorkerFailure(&ctx.detail) ||
           !armr_live_activity_mark_quiesced_v1(activity.get(),reason,sizeof reason))return false;
        if(guest_owner_presentation&&!b->gles().RestoreHostOwnerEgl(&ctx.detail))return false;
        return clazz.release(&ctx.detail);
    };
    if(!create_current({}))return fail("native activity start failed");
    const auto opened=Clock::now();
    const auto deadline=opened+std::chrono::seconds(timeout);
    const auto recreate_at=opened+std::chrono::milliseconds(timeout*500);
    for (;;) {
        if(b->threads().process_exit_requested()) {
            ctx.detail="native Activity guest process exit requested code="+std::to_string(b->threads().process_exit_code());
            return fail("native activity guest requested exit during the owner event loop");
        }
        if(!b->threads().CheckCompletedWorkerFailure(&ctx.detail))
            return fail("native activity guest worker failed during the owner event loop");
        if(!query_finish())return fail("native activity finish query failed");
        if(requested_finish) {
            if(!drain_worker_input())return fail("native activity finish input drain failed");
            break;
        }
        const auto start=Clock::now();
        std::vector<NativePointerEvent> pointers;
        std::vector<NativeKeyEvent> keys;
        std::vector<NativeWindowStateEvent> states;
        if(!b->gles().PumpEvents(&requested_close,&pointers,&ctx.detail) ||
           !b->gles().DrainKeyEvents(&keys,&ctx.detail) ||
           !b->gles().DrainWindowStateEvents(&states,&ctx.detail))
            return fail("native activity host event pump failed");
        // Merge actual ordered fronts, including releases before loss.
        std::size_t pi=0,ki=0,si=0;
        const auto last=(std::numeric_limits<std::uint64_t>::max)();
        while(pi<pointers.size() || ki<keys.size() || si<states.size()) {
            const auto pt=pi<pointers.size()?pointers[pi].enqueued_ns:last;
            const auto kt=ki<keys.size()?keys[ki].enqueued_ns:last;
            const auto st=si<states.size()?states[si].enqueued_ns:last;
            if(pi<pointers.size() && pt<=kt && pt<=st) {
                const auto& p=pointers[pi++];
                if(p.touch_contact) {
                    const float x=p.normalized_x*static_cast<float>(width-1);
                    const float y=p.normalized_y*static_cast<float>(height-1);
                    if(p.enqueued_ns>static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)()) ||
                       !armr_live_activity_contact_v1(activity.get(),p.cancel_if_active?4:static_cast<std::int32_t>(p.action),p.device,p.finger,
                                                      x,y,p.pressure,static_cast<std::int64_t>(p.enqueued_ns),reason,sizeof reason) ||
                       !b->gles().AcknowledgePointerEvent(p,&ctx.detail))return fail("native activity contact delivery failed");
                    continue;
                }
                // Preserve the coordinates, dimensions and timestamp of each accepted
                // sample. SDL/Win32 may coalesce motion before Rust receives it.
                const auto emit_motion = [&](auto action,const auto& v) {
                    if(v.client_width<=0 || v.client_height<=0 ||
                       v.enqueued_ns>static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)()))
                        return false;
                    const float x=static_cast<float>(static_cast<double>(v.x)*width/v.client_width);
                    const float y=static_cast<float>(static_cast<double>(v.y)*height/v.client_height);
                    return armr_live_activity_motion_v1(activity.get(),static_cast<std::int32_t>(action),x,y,
                        static_cast<std::int64_t>(v.enqueued_ns),reason,sizeof reason)!=0;
                };
                for (const auto& old : p.history)
                    if(!emit_motion(NativePointerAction::kMove,old)) return fail("native activity historical pointer queue failed");
                if(!emit_motion(p.action,p)) return fail("native activity pointer queue failed");
                if(!b->gles().AcknowledgePointerEvent(p,&ctx.detail))
                    return fail("native activity host event cleanup failed");
            } else if(ki<keys.size() && kt<=st) {
                const auto& k=keys[ki++];
                if(k.action==NativeKeyAction::kChar) continue; // no IME/text bridge
                const int key=AndroidKey(k.code);
                if(!key) continue;
                if(k.enqueued_ns>static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)()) ||
                    !armr_live_activity_key_v1(activity.get(),k.action==NativeKeyAction::kKeyDown?0:1,key,
                         static_cast<std::int64_t>(k.enqueued_ns),reason,sizeof reason))
                    return fail("native activity key queue failed");
            } else {
                const auto& state=states[si++];
                if(state.enqueued_ns>static_cast<std::uint64_t>((std::numeric_limits<std::int64_t>::max)()))
                    return fail("native activity host window state timestamp invalid");
                const auto action=state.action;
                const bool inactive=action==NativeWindowStateAction::kFocusLost ||
                                    action==NativeWindowStateAction::kMinimized;
                if(inactive && (activity_window_flags&2u)!=0) {
                    if(!send_pad(0,state.enqueued_ns)||!armr_live_activity_cancel_keys_v1(activity.get(),
                        static_cast<std::int64_t>(state.enqueued_ns),reason,sizeof reason) ||
                        !drain_before_inactive() || !query_finish())
                        return fail("native activity cancellation before inactive state failed");
                    if(requested_finish)break;
                }
                const auto previous=activity_window_flags;
                if(!armr_live_activity_window_state_v1(activity.get(),
                       static_cast<std::uint32_t>(action),&activity_window_flags,reason,sizeof reason))
                    return fail("native activity window-state transition failed");
                std::printf("ARMR_NATIVE_ACTIVITY_WINDOW_STATE action=%u old=%u new=%u\n",
                            static_cast<unsigned>(action),previous,activity_window_flags);
                if(!query_finish())return fail("native activity finish query after window state failed");
                if(requested_finish)break;
            }
        }
        // Owner-driven apps still paint inside the actual redraw callback.
        // A worker-presentation profile owns its EGL context and swap loop;
        // issuing another owner Present would overwrite the worker's frame.
        bool cpu_active=false;
        if(!requested_finish && !send_pad(activity_window_flags==3u?b->gles().ControllerFocusMode():0))
            return fail("native gamepad delivery failed");
        if(!requested_finish&&activity_window_flags==3u&&!b->gles().DrainCpuWindow(&cpu_active,&ctx.detail))
            return fail("native CPU window presentation failed");
        saw_cpu=saw_cpu||cpu_active;
#ifndef _WIN32
        if(worker_presentation && activity_window_flags==3u && !b->gles().DrainWorkerWindow(&ctx.detail))
            return fail("worker output presentation failed");
#endif
        if(!worker_presentation && !requested_finish && activity_window_flags==3u) {
            if(!armr_live_activity_draw_v1(activity.get(),reason,sizeof reason))return fail("native activity redraw failed");
            if(!guest_owner_presentation&&!cpu_active) {
                if(!b->gles().Present("native-activity",&ctx.detail))return fail("native activity presentation failed");
                ++frames;
            }
        }
        if(!query_finish())return fail("native activity finish query failed");
        if(requested_close || requested_finish || Clock::now()>=deadline) {
            if(!drain_worker_input())return fail("native activity close input drain failed");
            break;
        }
        // A pending timed recreation waits until actual visible focus;
        // the original close deadline still bounds the session.
        if(profile.native_activity_recreate_once && !recreated &&
           activity_window_flags==3u && Clock::now()>=recreate_at) {
            if(!drain_worker_input() || !query_finish())return fail("native activity recreate input drain failed");
            if(requested_finish)break;
            std::vector<std::uint8_t> saved(ARMR_NATIVE_ACTIVITY_MAX_SAVED_BYTES);
            std::size_t saved_size=0;
            const bool saved_ok=armr_live_activity_save_v1(activity.get(),saved.data(),saved.size(),
                                                          &saved_size,reason,sizeof reason)!=0;
            if(!query_finish())return fail("native activity finish query after save failed");
            if(requested_finish)break; // a genuine Finish wins over recreation
            if(!saved_ok || saved_size>saved.size())return fail("native activity save-instance callback failed");
            saved.resize(saved_size);
            if(!close_current(false))return fail("native activity old instance teardown failed");
            // Retain the destroyed, proven-quiesced allocation while opening
            // its successor. The exact guest NativeActivity address cannot be
            // recycled into the new identity during this recreation.
            retired=std::move(activity);
            if(!create_current(saved))return fail("native activity recreation failed");
            retired.reset();
            recreated=true;
            recreated_bytes=saved_size;
            std::printf("ARMR_NATIVE_ACTIVITY_RECREATED saved_bytes=%zu\n",saved_size);
            continue;
        }
        const auto elapsed=std::chrono::duration_cast<std::chrono::milliseconds>(Clock::now()-start).count();
        const auto delay=armr_frame_delay(16,static_cast<std::uint64_t>(elapsed));
        if(delay)std::this_thread::sleep_for(std::chrono::milliseconds(delay));
    }
    if(!close_current(true))return fail("native activity close callbacks or worker cleanup failed");
    if(worker_presentation||guest_owner_presentation||saw_cpu) {
        const auto final_presents=b->gles().present_count();
        if(final_presents<initial_presents || (final_presents==initial_presents && !requested_finish))
            return fail("native activity guest produced no driver presentation");
        frames=final_presents-initial_presents;
    }
#ifndef _WIN32
    if(worker_presentation && !b->gles().DrainWorkerWindow(&ctx.detail))return fail("final worker output presentation failed");
#endif
    activity.reset();
    const char* exit_reason=b->threads().process_exit_requested()?"guest-process":requested_finish?"finished":requested_close?"closed":"timeout";
    std::printf("ARMR_NATIVE_ACTIVITY=pass frames=%llu exit=%s presentation=%s recreated=%u saved_bytes=%zu\n",
        static_cast<unsigned long long>(frames),exit_reason,
        saw_cpu?"cpu-window":worker_presentation?"worker":guest_owner_presentation?"guest_owner":"owner",recreated?1u:0u,recreated_bytes);
    return true;
}
} // namespace activity_host
} // namespace isomr
