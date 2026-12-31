#include "bionic_runtime.h"


#include <cstdio>
#include <algorithm>
#include <cstring>
#include <utility>

namespace isomr {
namespace {

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

void CopyNativeError(char* out,std::size_t capacity,const std::string& text) noexcept {
    if(!out || !capacity) return;
    // Keep the standard algorithm callable when the Windows SDK imports its min macro.
    const auto n = (std::min)(capacity - 1, text.size());
    std::memcpy(out,text.data(),n);
    out[n]=0;
}
using Entry=int (*)(const ArmrRtRuntime*,void*,ArmrBionicOperation,char*,std::size_t);
template<class Work>
bool RunOwned(const ArmrRtRuntime* runtime,Entry entry,Work work,std::string* error) {
    char message[1024]{};
    const auto call=[](void* context,char* out,std::size_t n) -> int {
        try {
            std::string why;
            if((*static_cast<Work*>(context))(&why))return 1;
            CopyNativeError(out,n,why);
        } catch(...) { CopyNativeError(out,n,"native Bionic operation threw"); }
        return 0;
    };
    const bool ok=entry(runtime,&work,call,message,sizeof message)!=0;
    if(!ok)SetError(error,message);
    return ok;
}
}  // namespace

BionicRuntime::BionicRuntime(
    std::uint64_t heap_base, std::size_t heap_capacity,
    std::uint64_t import_base,
    BionicThreads::GuestExecutorFactory executor_factory,
    std::vector<BionicFileMount> file_mounts,
    std::string current_directory,
    std::size_t import_capacity,
    GuestJniBackend* jni_backend,
    std::size_t heap_watch_allocation_size,
    std::size_t heap_watch_range_offset,
    std::size_t heap_watch_range_size,
    bool import_journal_enabled,
    std::unordered_set<std::string> dlopen_sibling_libraries,
    BionicNanosleepBackend nanosleep_backend,
    BionicWaitableTimerApi waitable_timer_api,
    bool nanosleep_callsite_telemetry_enabled,
    NativeOpenSlMode opensl_mode)
    : heap_(heap_base, heap_capacity, heap_watch_allocation_size,
            heap_watch_range_offset, heap_watch_range_size),
      address_space_(&heap_),
      thread_state_(&heap_),
      time_(&heap_, &address_space_, &thread_state_, {}, nanosleep_backend,
            std::move(waitable_timer_api),
            nanosleep_callsite_telemetry_enabled),
      files_(&heap_, &address_space_, &thread_state_, std::move(file_mounts),
             std::move(current_directory)),
      dynamic_loader_(&thread_state_,
                      executor_factory,
                      std::move(dlopen_sibling_libraries)),
      tls_(&thread_state_, &address_space_),
      rust_modules_(&heap_, &address_space_, &thread_state_, &files_, tls_.get(), time_.get()),
      sync_(&address_space_),
      jni_(&heap_, &address_space_, &thread_state_, &files_, jni_backend),
      jumps_(&address_space_, &thread_state_),
      gles_(&heap_, &address_space_),
      imports_(import_base, import_capacity, import_journal_enabled),
      threads_(&heap_, &address_space_, &thread_state_, &tls_,
               std::move(executor_factory),
               [this](std::string* error) {
                   if (!time_.AttachCurrentThread(error)) return false;
                   if (jni_.AttachCurrentThread(error)) return true;
                   std::string ignored;
                   (void)time_.DetachCurrentThread(&ignored);
                   return false;
               },
               [this](std::string* error) {
                   if (!jni_.DetachCurrentThread(error)) return false;
                   if (time_.DetachCurrentThread(error)) return true;
                   std::string ignored;
                   (void)jni_.AttachCurrentThread(&ignored);
                   return false;
               }),
      opensl_(&heap_, &address_space_, opensl_mode, &threads_, &files_),
      aaudio_(&address_space_,&heap_,&threads_) {
    jni_.SetMonitorCancellation([this] { return threads_.process_exit_requested(); });
    std::fprintf(stderr,
                 "ISOMR_BIONIC_RUNTIME_CTOR this=%p heap=%p space=%p "
                 "base=%llx\n",
                 static_cast<const void*>(this),
                 static_cast<const void*>(&heap_),
                 static_cast<const void*>(&address_space_),
                 static_cast<unsigned long long>(heap_base));
    std::fflush(stderr);
}

bool BionicRuntime::Initialize(std::string* error) {
    return Initialize({}, error);
}

bool BionicRuntime::Initialize(
    const std::vector<std::string>& fail_closed_imports,std::string* error) {
    return RunOwned(rust_modules_.get(),armr_rt_bionic_initialize_v1,
        [&](std::string* why){return InitializeNative(fail_closed_imports,why);},error);
}
bool BionicRuntime::InitializeNative(
    const std::vector<std::string>& fail_closed_imports,std::string* error) {
    if (!files_.configuration_valid()) {
        SetError(error, "bionic filesystem current directory is not mounted");
        return false;
    }
    if (!time_.ValidateConfiguration(error)) return false;
    dynamic_loader_.Bind(rust_modules_.get(), &imports_);
    if (!gles_.Initialize(error) ||
        !rust_modules_.RegisterImports(&imports_, error, &jni_, &sync_, &threads_) ||
        !jumps_.RegisterImports(&imports_, error) ||
        !gles_.RegisterImports(&imports_, error) ||
        !jni_.RegisterImports(&imports_, error) ||
        !opensl_.RegisterImports(&imports_, error) ||
        !aaudio_.RegisterImports(&imports_, error) ||
        !rust_modules_.RegisterProcessSymbols(&imports_,error))
        return false;
    // The Rust catalog owns the Android LP64 data objects.
    for (const std::string& name : fail_closed_imports) {
        if (imports_.Contains(name)) continue;
        // _ZTH<name> symbols are undefined-weak thread_local init helpers.
        // When no loaded module provides one the call is a no-op (the variable
        // is statically initialized or owned by another module's init), so it
        // must not abort the guest.
        if (name.rfind("_ZTH", 0) == 0) {
            if (!imports_.Register(
                    name,
                    [](Aarch64ImportRegistry::Registers*, std::string*) {
                        return true;
                    },
                    error))
                return false;
            continue;
        }
        if (!imports_.Register(
                name,
                [this, name](Aarch64ImportRegistry::Registers* registers,
                             std::string* dispatch_error) {
                    std::uint64_t stack_argument = 0;
                    const bool stack_argument_read =
                        registers->stack_pointer != 0 &&
                        address_space_.Read(registers->stack_pointer,
                                            &stack_argument,
                                            sizeof(stack_argument));
                    SetError(dispatch_error,
                             "unimplemented guest import invoked: " + name +
                                 " x0=" +
                                 std::to_string((*registers)[0]) + " x1=" +
                                 std::to_string((*registers)[1]) + " x2=" +
                                 std::to_string((*registers)[2]) + " x3=" +
                                 std::to_string((*registers)[3]) + " x4=" +
                                 std::to_string((*registers)[4]) + " x5=" +
                                 std::to_string((*registers)[5]) + " x6=" +
                                 std::to_string((*registers)[6]) + " x7=" +
                                 std::to_string((*registers)[7]) + " sp=" +
                                 std::to_string(registers->stack_pointer) +
                                 " stack0=" +
                                 (stack_argument_read
                                      ? std::to_string(stack_argument)
                                      : std::string("unreadable")));
                    return false;
                },
                error))
            return false;
    }
    if (!imports_.Seal(error) ||
        !gles_.ResolveVaoTrampolines(&imports_, error) ||
        !jni_.Initialize(imports_, error))
        return false;
    return true;
}

bool BionicRuntime::AttachModules(Elf64ModuleSet* modules, std::string* error) {
    return RunOwned(rust_modules_.get(),armr_rt_bionic_live_v1,
        [&](std::string* why){return AttachModulesNative(modules,why);},error);
}
bool BionicRuntime::AttachModulesNative(Elf64ModuleSet* modules, std::string* error) {
    if (!address_space_.AttachModules(modules, error)) return false;
    return dynamic_loader_.AttachModules(modules, error);
}

bool BionicRuntime::AttachCurrentThread(std::string* error) {
    return RunOwned(rust_modules_.get(),armr_rt_bionic_live_v1,
        [&](std::string* why){return AttachCurrentThreadNative(why);},error);
}
bool BionicRuntime::AttachCurrentThreadNative(std::string* error) {
    if (!thread_state_.AttachCurrentThread(error)) return false;
    if (!time_.AttachCurrentThread(error)) {
        std::string ignored;
        (void)thread_state_.DetachCurrentThread(&ignored);
        return false;
    }
    if (jni_.AttachCurrentThread(error)) return true;
    std::string ignored;
    (void)time_.DetachCurrentThread(&ignored);
    (void)thread_state_.DetachCurrentThread(&ignored);
    return false;
}

bool BionicRuntime::DetachCurrentThread(std::string* error) {
    return RunOwned(rust_modules_.get(),armr_rt_bionic_live_v1,
        [&](std::string* why){return DetachCurrentThreadNative(why);},error);
}
bool BionicRuntime::DetachCurrentThreadNative(std::string* error) {
    if (tls_.current_thread_destructor_count() != 0) {
        SetError(error,
                 "current thread has pending guest TLS destructors");
        return false;
    }
    if (!tls_.ClearCurrentThreadValues(error)) return false;
    if (!jni_.DetachCurrentThread(error)) return false;
    if (!time_.DetachCurrentThread(error)) {
        std::string ignored;
        (void)jni_.AttachCurrentThread(&ignored);
        return false;
    }
    if (thread_state_.DetachCurrentThread(error)) return true;
    std::string ignored;
    (void)time_.AttachCurrentThread(&ignored);
    (void)jni_.AttachCurrentThread(&ignored);
    return false;
}

bool BionicRuntime::RunShutdownStage(std::uint32_t stage,std::string* error) {
    switch(stage) {
    case ARMR_BIONIC_AUDIO: aaudio_.Shutdown();return opensl_.Shutdown(error);
    case ARMR_BIONIC_JUMPS:return jumps_.Shutdown(error);
    case ARMR_BIONIC_TIME:return time_.Shutdown(error);
    case ARMR_BIONIC_SYNC:return sync_.Shutdown(error);
    case ARMR_BIONIC_MODULES:return rust_modules_.Shutdown(error);
    case ARMR_BIONIC_JNI:return jni_.Shutdown(error);
    case ARMR_BIONIC_GLES:return gles_.Shutdown(error);
    case ARMR_BIONIC_DYNAMIC_LOADER:return dynamic_loader_.Shutdown(error);
    case ARMR_BIONIC_PROCESS_SYMBOLS:return rust_modules_.ReleaseProcessSymbols(error);
    default:SetError(error,"unknown native Bionic resource stage");return false;
    }
}
bool BionicRuntime::Shutdown(std::string* error) {
    char message[1024]{};
    const auto stage=[](void* raw,std::uint32_t id,char* out,std::size_t n)->int{
        try {
            std::string why;
            if(static_cast<BionicRuntime*>(raw)->RunShutdownStage(id,&why))return 1;
            CopyNativeError(out,n,why);
        } catch(...) { CopyNativeError(out,n,"native Bionic shutdown stage threw"); }
        return 0;
    };
    const bool ok=armr_rt_bionic_shutdown_v1(rust_modules_.get(),this,stage,message,sizeof message)!=0;
    if(!ok)SetError(error,message);
    return ok;
}

}  // namespace isomr
