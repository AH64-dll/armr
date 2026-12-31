#include "aarch64_profile_runtime.h"
#include "armr_jvm.h"

#include "aarch64_guest_session.h"
#include "bionic_runtime.h"
#include "elf64_modules.h"

#include "host_platform.h"

#include <algorithm>
#include <array>
#include <chrono>
#include <cstdio>
#include <limits>
#include <memory>
#include <sstream>
#include <set>
#include <utility>
#include <atomic>

namespace isomr {

extern std::atomic<std::uint64_t> g_armr_instructions_executed;


namespace {
// Attached-thread call sessions register under this base OR'd with the
// caller's errno slot so their keys cannot collide with guest pthread
// handles, which come from the same guest heap allocator.
constexpr std::uint64_t kCallSessionKeyBase = 0x8000000000000000ULL;
}  // namespace
namespace {

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

// Normalize x0 to JNI's 32-bit return type. Upper register bits are
// unspecified for a guest jint and must not affect library acceptance.
bool AcceptLibraryVersion(std::uint64_t raw, std::string_view module,
                          std::string* error) {
    const auto result = static_cast<std::uint32_t>(raw);
    if (armr_jni_library_version_supported_v1(result)) return true;
    std::ostringstream message;
    message << "JNI_OnLoad returned ";
    if (result == UINT32_MAX) message << "JNI_ERR";
    else message << "unsupported Android JNI version 0x" << std::hex << result;
    message << " in " << module;
    SetError(error, message.str());
    return false;
}

std::string FormatFinalizerContext(const Elf64ModuleSet* modules,
                                   const ArmrRtFinalizer& finalizer) {
    std::ostringstream message;
    message << " function=";
    const std::optional<Elf64ResolvedCodeAddress> resolved =
        modules != nullptr
            ? modules->ResolveCodeAddress(finalizer.function)
            : std::nullopt;
    if (resolved) {
        message << resolved->module << "+0x" << std::hex
                << resolved->offset;
    } else {
        message << "unresolved-0x" << std::hex << finalizer.function;
    }
    message << " argument=0x" << std::hex << finalizer.argument
            << " dso=0x" << finalizer.dso;
    return message.str();
}

bool ValidateCodeSubstitutions(
    const std::vector<Aarch64GuestCodeSubstitution>& substitutions,
    std::string* error) {
    constexpr std::size_t kMaximumSubstitutions = 64;
    if (substitutions.size() > kMaximumSubstitutions) {
        SetError(error, "profile code substitution count exceeds its bound");
        return false;
    }
    std::set<std::string> names;
    std::set<std::pair<std::string, std::uint64_t>> targets;
    for (const Aarch64GuestCodeSubstitution& substitution : substitutions) {
        if (substitution.import_name.empty() ||
            substitution.import_name.size() > 1024 ||
            (substitution.module_offset & 3U) != 0 ||
            !substitution.handler_factory) {
            SetError(error, "profile code substitution is invalid");
            return false;
        }
        if (!names.insert(substitution.import_name).second ||
            !targets
                 .insert({substitution.module,
                          substitution.module_offset})
                 .second) {
            SetError(error, "profile code substitution is duplicated");
            return false;
        }
    }
    return true;
}

// Rust owns the cache and the lifetime of each native shared_ptr.
// Keep all C++ object construction and exceptions inside these callbacks.
template<class Create, class Invoke>
bool WithSession(ArmrProfile* profile, std::uint64_t thread, bool attached,
                 Create create, Invoke invoke) {
    using Handle = std::shared_ptr<Aarch64GuestSession>;
    struct Context {
        Create& make;
        Invoke& run;
    } ctx{create, invoke};
    return armr_profile_session(
        profile, thread, attached, &ctx,
        [](void* raw, int primary) noexcept -> void* {
            try {
                auto session = static_cast<Context*>(raw)->make(primary != 0);
                if (session) return new Handle(std::move(session));
            } catch (...) {}
            return nullptr;
        },
        [](void* raw, void* handle) noexcept -> int {
            try {
                return static_cast<Context*>(raw)->run(
                    static_cast<Handle*>(handle)->get());
            } catch (...) { return 0; }
        },
        [](void* handle) noexcept { delete static_cast<Handle*>(handle); }) != 0;
}

}  // namespace

Aarch64ProfileRuntime::Aarch64ProfileRuntime(
    Aarch64ProfileRuntimeConfig config)
    : profile_(armr_profile_create(), armr_profile_destroy),
      config_(std::move(config)) {
    if (!profile_) throw std::bad_alloc();
    config_.host_dependencies.insert("libbinder_ndk.so"); // registered data-only subset, not an IPC provider
    if (NativeAAudio::Available()) config_.host_dependencies.insert("libaaudio.so");
}

bool Aarch64ProfileRuntime::Step(ArmrProfileStep op, std::string* error,
                                  std::span<const std::uint64_t> values) const {
    struct Context {
        const Aarch64ProfileRuntime* self;
        std::string* error;
    } ctx{this, error};
    auto invoke = [](void* raw, std::uint32_t kind, std::size_t index,
                     std::uint64_t function, std::uint64_t argument,
                     std::uint64_t dso, ArmrRtText emit, void* dest) {
        auto* self = static_cast<Context*>(raw)->self;
        try {
            if (kind == 0) {
                std::fprintf(stdout, "ISOMR_CTR_INIT addr=0x%llx index=%zu\n",
                             static_cast<unsigned long long>(function), index);
                self->InstallDiagnostics(self->main_session_.get());
            }
            std::array<std::uint64_t, 8> args{argument};
            std::uint64_t ignored = 0;
            std::string detail;
            if (self->main_session_ &&
                self->main_session_->Call(function, args, &ignored, &detail))
                return 1;
            if (kind == 1)
                detail = FormatFinalizerContext(self->modules_.get(),
                             {function, argument, dso}) + " failed: " + detail;
            emit(dest, detail.data(), detail.size());
        } catch (...) {
            constexpr char message[] = "guest session callback threw";
            emit(dest, message, sizeof(message) - 1);
        }
        return 0;
    };
    const auto receive = [](void* raw, const char* data, std::size_t n) {
        auto* out = static_cast<Context*>(raw)->error;
        if (out) {
            try { out->assign(data, n); } catch (...) { out->clear(); }
        }
    };
    const auto* runtime = runtime_ ? runtime_->rust_modules().get() : nullptr;
    return armr_profile_step(profile_.get(), op, values.data(), values.size(),
                             runtime, &ctx, invoke, receive) != 0;
}

Aarch64ProfileRuntime::~Aarch64ProfileRuntime() {
    pc_sampler_stop_.store(true, std::memory_order_relaxed);
    if (pc_sampler_thread_.joinable()) pc_sampler_thread_.join();
    main_session_.reset();
    // The cached sessions give their processor back to exclusive_monitor_ and
    // use runtime_, so they must go before both.
    armr_profile_forget(profile_.get(), 0, 1);
    if (main_attached_ && runtime_ != nullptr) {
        std::string ignored;
        (void)runtime_->DetachCurrentThread(&ignored);
    }
    runtime_.reset();
    modules_.reset();
}

bool Aarch64ProfileRuntime::Load(const std::wstring& root_library,
                                 std::string* error) {
    const std::array<std::uint64_t, 8> settings{
        root_library.empty() ? 0ULL : 1ULL, config_.heap_capacity,
        config_.import_capacity, config_.stack_size, config_.instruction_budget,
        config_.heap_watch_allocation_size, config_.heap_watch_range_offset,
        config_.heap_watch_range_size};
    if (!Step(ARMR_PROFILE_LOADING, error, settings)) return false;
    if (!ValidateCodeSubstitutions(config_.code_substitutions, error))
        return false;
    std::set<std::string> requested_imports;
    if (config_.fail_closed_unimplemented_imports) {
        std::uint64_t fallback = 0x6b0000000000ULL;
        Elf64ModuleSet preflight(
            [&](std::string_view name) -> std::optional<std::uint64_t> {
                if (name.empty() || name.size() > 1024 ||
                    !std::all_of(name.begin(), name.end(),
                                 [](unsigned char value) {
                                     return value >= 0x21 && value <= 0x7e;
                                 }))
                    return std::nullopt;
                requested_imports.emplace(name);
                fallback += 8;
                return fallback;
            },
            config_.host_dependencies);
        const Elf64ModuleLoadResult preflight_root = preflight.LoadRoot(
            root_library, config_.first_module_base);
        if (preflight_root.root == nullptr) {
            SetError(error, "profile import preflight failed for root library: " +
                                preflight_root.error);
            return false;
        }
        // Match deterministic Rust discovery order when preflighting optional
        // siblings; callers may supply an unordered set directly.
        const std::set<std::string> ordered_siblings(
            config_.dlopen_sibling_libraries.begin(),
            config_.dlopen_sibling_libraries.end());
        for (const std::string& sibling : ordered_siblings) {
            if (sibling.empty() || sibling == "." || sibling == ".." ||
                sibling.find('/') != std::string::npos ||
                sibling.find('\\') != std::string::npos ||
                sibling.find(':') != std::string::npos) {
                SetError(error,
                         "profile preflight sibling name is unsafe");
                return false;
            }
            const Elf64DynamicLoadResult sibling_load =
                preflight.LoadSibling(sibling);
            if (sibling_load.module == nullptr) {
                SetError(error,
                         "profile import preflight failed for sibling " +
                             sibling + ": " + sibling_load.error);
                return false;
            }
            if (!sibling_load.new_modules.empty() &&
                !preflight.CommitDynamicLoad(sibling_load.new_modules,
                                             error)) {
                if (error != nullptr)
                    *error = "profile import preflight sibling " + sibling +
                             " commit failed: " + *error;
                return false;
            }
        }
    }
    exclusive_monitor_ = std::make_unique<Aarch64ExclusiveMonitor>(64);
    const auto executor_factory =
        [this](BionicThreads::GuestExecutorContext context,
               std::string* factory_error) -> BionicThreads::GuestCall {
        if (modules_ == nullptr || runtime_ == nullptr) {
            SetError(factory_error, "profile modules are not loaded");
            return {};
        }
        const auto create_session =
            [this, context](bool primary, std::string* create_error)
                -> std::shared_ptr<Aarch64GuestSession> {
            Aarch64GuestProcessExitCancellation process_exit_cancellation;
            process_exit_cancellation.requested =
                context.process_exit_cancellation_requested;
            process_exit_cancellation.observed =
                context.process_exit_cancellation_observed;
            static std::atomic<std::uint64_t> create_sess_exec{0};
            const std::uint64_t n_exec = ++create_sess_exec;
            if ((n_exec % 2000) == 1)
                std::fprintf(stderr,
                             "ISOMR_CREATE_SESS exec n=%llu worker=%d "
                             "th=0x%llx stacksize=0x%zx\n",
                             (unsigned long long)n_exec,
                             (int)context.worker_execution,
                             (unsigned long long)context.thread_handle,
                             config_.stack_size);
            std::unique_ptr<Aarch64GuestSession> created =
                Aarch64GuestSession::Create(
                    exclusive_monitor_.get(), modules_.get(),
                    &runtime_->imports(), &runtime_->heap(),
                    context.thread_handle, config_.stack_size,
                    config_.instruction_budget, create_error,
                    config_.memory_capture, context.execution_telemetry,
                    std::move(process_exit_cancellation));
            if (!created) return nullptr;
            if (context.worker_execution) {
                const std::uint64_t worker_slice_instruction_budget =
                    context.execution_slice_ticks != 0
                        ? context.execution_slice_ticks
                        : config_.instruction_budget;
                if (!created->SetOwnerThreadInterSliceCallback(
                        worker_slice_instruction_budget,
                        [](std::string*) { return true; }, create_error,
                        /*renew_total_budget_after_slice=*/true))
                    return nullptr;
            } else {
                static const bool instr_count = [] {
                    return host::EnvFlag("ISOMR_PC_SAMPLE");
                }();
                if (instr_count) {
                    // Renewing inter-slice callback forces periodic slice
                    // boundaries so AddTicks ticks the session (measurement).
                    if (!created->SetOwnerThreadInterSliceCallback(
                            20000000ULL, [](std::string*) { return true; },
                            create_error,
                            /*renew_total_budget_after_slice=*/true))
                        return nullptr;
                }
            }
            std::shared_ptr<Aarch64GuestSession> session(std::move(created));
            InstallDiagnostics(session.get());
            if (primary) RegisterSignalSession(context.thread_handle, session);
            return session;
        };
        const auto thread = context.thread_handle;
        if (context.worker_execution) {
            auto worker = create_session(true, factory_error);
            if (!worker) return {};
            return [this, worker](std::uint64_t function,
                                  const std::array<std::uint64_t, 8>& args,
                                  std::uint64_t* result, std::string* detail) {
                InstallDiagnostics(worker.get());
                const bool ok = worker->Call(function, args, result, detail);
                TraceRoutine(function, ok);
                return ok;
            };
        }
        return [this, thread, create_session](
                   std::uint64_t function,
                   const std::array<std::uint64_t, 8>& args,
                   std::uint64_t* result, std::string* detail) {
            return WithSession(profile_.get(), thread, false,
                [&](bool primary) { return create_session(primary, detail); },
                [&](Aarch64GuestSession* session) {
                    InstallDiagnostics(session);
                    const bool ok = session->Call(function, args, result, detail);
                    TraceRoutine(function, ok);
                    return ok;
                });
        };
    };
    runtime_ = std::make_unique<BionicRuntime>(
        config_.heap_base, config_.heap_capacity, config_.import_base,
        executor_factory, config_.file_mounts,
        config_.guest_current_directory, config_.import_capacity,
        config_.jni_backend, config_.heap_watch_allocation_size,
        config_.heap_watch_range_offset, config_.heap_watch_range_size,
        config_.import_journal_enabled, config_.dlopen_sibling_libraries,
        config_.nanosleep_backend, BionicWaitableTimerApi{},
        config_.nanosleep_callsite_telemetry_enabled, config_.opensl_mode);
    // A detached thread's executor/session entries pin an exclusive-monitor
    // processor slot for the whole run; thread churn (il2cpp workers calling
    // guest comparators) would otherwise exhaust the fixed slot capacity.
    runtime_->thread_state().SetDetachObserver(
        [this](std::uint64_t storage) {
            if (storage == 0) return;
            armr_profile_forget(profile_.get(), storage, 0);
            {
                const std::lock_guard lock(signal_sessions_mutex_);
                signal_sessions_.erase(storage);
                signal_sessions_.erase(kCallSessionKeyBase | storage);
            }
        });
    for (const Aarch64GuestCodeSubstitution& substitution :
         config_.code_substitutions) {
        Aarch64ImportRegistry::Handler handler =
            substitution.handler_factory(runtime_.get());
        if (!handler) {
            SetError(error,
                     "profile code substitution handler is unavailable");
            return false;
        }
        if (!runtime_->imports().Register(substitution.import_name,
                                          std::move(handler), error))
            return false;
    }
    const std::vector<std::string> fail_closed_imports(
        requested_imports.begin(), requested_imports.end());
    if (!runtime_->jni().ConfigureCompatibility(
            config_.jni_compatibility, error) ||
        !runtime_->Initialize(fail_closed_imports, error))
        return false;
    const auto fail_after_runtime_initialize = [this, error]() {
        std::string failure =
            error != nullptr && !error->empty()
                ? *error
                : "profile runtime load failed after initialization";
        main_session_.reset();
        if (main_attached_) {
            std::string detach_error;
            if (!runtime_->DetachCurrentThread(&detach_error))
                failure += "; detach cleanup failed: " + detach_error;
            main_attached_ = false;
        }
        std::string shutdown_error;
        if (!runtime_->Shutdown(&shutdown_error))
            failure += "; runtime cleanup failed: " + shutdown_error;
        SetError(error, std::move(failure));
        return false;
    };
    modules_ = std::make_unique<Elf64ModuleSet>(
        [this](std::string_view name) {
            return runtime_->imports().Resolve(name);
        },
        config_.host_dependencies);
    const Elf64ModuleLoadResult load =
        modules_->LoadRoot(root_library, config_.first_module_base);
    if (load.root == nullptr) {
        SetError(error, load.error.empty() ? "profile module load failed"
                                           : load.error);
        return fail_after_runtime_initialize();
    }
    for (const Aarch64GuestCodeSubstitution& substitution :
         config_.code_substitutions) {
        const std::optional<std::uint64_t> callable =
            runtime_->imports().ResolveCallable(substitution.import_name);
        const std::uint64_t import_base = runtime_->imports().guest_base();
        constexpr std::uint64_t kImportCellSize = 8;
        if (!callable || *callable < import_base ||
            (*callable - import_base) % kImportCellSize != 0) {
            SetError(error,
                     "profile code substitution import is unresolved");
            return fail_after_runtime_initialize();
        }
        const std::uint64_t index =
            (*callable - import_base) / kImportCellSize;
        if (index >= 65535) {
            SetError(error,
                     "profile code substitution immediate is out of range");
            return fail_after_runtime_initialize();
        }
        const std::uint32_t immediate =
            static_cast<std::uint32_t>(index + 1);
        const std::array<std::uint32_t, 2> replacement{
            0xd4000001U | (immediate << 5), 0xd65f03c0U};
        if (!modules_->InstallCodeSubstitution(
                substitution.module, substitution.module_offset,
                substitution.expected, replacement, error)) {
            if (error != nullptr)
                *error = "profile code substitution " +
                         substitution.import_name + " failed: " + *error;
            return fail_after_runtime_initialize();
        }
    }
    entry_point_ = load.root->entry_point();
    if (!runtime_->AttachModules(modules_.get(), error) ||
        !runtime_->AttachCurrentThread(error))
        return fail_after_runtime_initialize();
    main_attached_ = true;
    const std::optional<std::uint64_t> thread_pointer =
        runtime_->thread_state().CurrentErrnoAddress();
    if (!thread_pointer) {
        SetError(error, "profile main thread has no guest thread pointer");
        return fail_after_runtime_initialize();
    }
    Aarch64GuestProcessExitCancellation process_exit_cancellation;
    BionicThreads* threads = &runtime_->threads();
    process_exit_cancellation.requested = [threads] {
        return threads->process_exit_requested();
    };
    process_exit_cancellation.observed = [] {};
    main_session_ = Aarch64GuestSession::Create(
        exclusive_monitor_.get(), modules_.get(), &runtime_->imports(),
        &runtime_->heap(),
        *thread_pointer, config_.stack_size, config_.instruction_budget,
        error, config_.memory_capture, nullptr,
        std::move(process_exit_cancellation));
    if (!main_session_) return fail_after_runtime_initialize();
    {
        static const bool instr_count = [] {
            return host::EnvFlag("ISOMR_PC_SAMPLE");
        }();
        if (instr_count) {
            std::string ignored;
            (void)main_session_->SetOwnerThreadInterSliceCallback(
                20000000ULL, [](std::string*) { return true; }, &ignored,
                /*renew_total_budget_after_slice=*/true);
        }
    }
    InstallDiagnostics(main_session_.get());
    EnsurePcSampler();
    const auto initializers = modules_->Initializers();
    if (!Step(ARMR_PROFILE_ATTACH, error, initializers))
        return fail_after_runtime_initialize();
    return true;
}

bool Aarch64ProfileRuntime::RunInitializers(std::string* error) {
    return Step(ARMR_PROFILE_INITIALIZE, error);
}

std::optional<std::uint64_t> Aarch64ProfileRuntime::FindExport(
    std::string_view name) const {
    return Loaded() && modules_ != nullptr ? modules_->FindExport(name)
                                          : std::nullopt;
}

std::optional<std::uint64_t> Aarch64ProfileRuntime::FindRootExport(std::string_view name) const {
    return Loaded() && modules_ != nullptr ? modules_->FindRootExport(name) : std::nullopt;
}

bool Aarch64ProfileRuntime::Call(
    std::uint64_t function,
    const std::array<std::uint64_t, 8>& arguments, std::uint64_t* result,
    std::string* error) {
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    InstallDiagnostics(main_session_.get());
    return main_session_->Call(function, arguments, result, error);
}

bool Aarch64ProfileRuntime::CallEntry(
    std::uint64_t function,
    const std::vector<Aarch64CallArgument>& arguments,
    Aarch64CallResult* result, std::string* error) {
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    InstallDiagnostics(main_session_.get());
    return main_session_->CallEntry(function, arguments, result, error);
}

bool Aarch64ProfileRuntime::CallExport(
    std::string_view name,
    const std::array<std::uint64_t, 8>& arguments, std::uint64_t* result,
    std::string* error) {
    if (Loaded() && !Owner()) {
        SetError(error, "profile runtime main session belongs to its load thread");
        return false;
    }
    const std::optional<std::uint64_t> function = FindExport(name);
    if (!function) {
        SetError(error, "profile export is unavailable: " +
                            std::string(name));
        return false;
    }
    return Call(*function, arguments, result, error);
}

bool Aarch64ProfileRuntime::CallExportEntry(
    std::string_view name,
    const std::vector<Aarch64CallArgument>& arguments,
    Aarch64CallResult* result, std::string* error) {
    if (Loaded() && !Owner()) {
        SetError(error, "profile runtime main session belongs to its load thread");
        return false;
    }
    const std::optional<std::uint64_t> function = FindExport(name);
    if (!function) {
        SetError(error, "profile export is unavailable: " +
                            std::string(name));
        return false;
    }
    return CallEntry(*function, arguments, result, error);
}

bool Aarch64ProfileRuntime::CallRegisteredNative(
    std::string_view class_type, std::string_view name,
    std::string_view signature,
    const std::vector<Aarch64CallArgument>& arguments,
    Aarch64CallResult* result, std::string* error) {
    if (!Ready() || runtime_ == nullptr ||
        main_session_ == nullptr) {
        SetError(error,
                 "profile runtime is not initialized for JNI native calls");
        return false;
    }
    if (!Owner()) {
        SetError(error,
                 "profile runtime main session belongs to its load thread");
        return false;
    }
    const std::optional<GuestJni::RegisteredNativeHandle> handle =
        runtime_->jni().FindRegisteredNative(class_type, name, signature);
    if (!handle) {
        SetError(error, "registered guest JNI native is unavailable: " +
                            std::string(class_type) + "." +
                            std::string(name) + std::string(signature));
        return false;
    }
    std::uint64_t function = 0;
    if (!runtime_->jni().ResolveRegisteredNativeTarget(*handle, &function,
                                                        error))
        return false;
    InstallDiagnostics(main_session_.get());
    return main_session_->CallEntry(function, arguments, result, error);
}

bool Aarch64ProfileRuntime::CallRegisteredNativeOnAttachedThread(
    std::string_view class_type, std::string_view name,
    std::string_view signature,
    const std::vector<Aarch64CallArgument>& arguments,
    Aarch64CallResult* result, std::string* error) {
    if (!Ready() || runtime_ == nullptr ||
        modules_ == nullptr || exclusive_monitor_ == nullptr) {
        SetError(error,
                 "profile runtime is not initialized for attached JNI native calls");
        return false;
    }
    if (Owner())
        return CallRegisteredNative(class_type, name, signature, arguments,
                                    result, error);
    const std::optional<std::uint64_t> thread_pointer =
        runtime_->thread_state().CurrentErrnoAddress();
    if (!thread_pointer || !runtime_->jni().CurrentEnvironmentAddress()) {
        SetError(error,
                 "profile runtime secondary calling thread is not attached");
        return false;
    }
    const std::optional<GuestJni::RegisteredNativeHandle> handle =
        runtime_->jni().FindRegisteredNative(class_type, name, signature);
    if (!handle) {
        SetError(error, "registered guest JNI native is unavailable: " +
                            std::string(class_type) + "." +
                            std::string(name) + std::string(signature));
        return false;
    }
    std::uint64_t function = 0;
    if (!runtime_->jni().ResolveRegisteredNativeTarget(*handle, &function,
                                                        error))
        return false;
    static std::atomic<std::uint64_t> call_sess_regnat{0};
    const std::uint64_t n_rn = ++call_sess_regnat;
    if ((n_rn % 20000) == 1) {
        std::fprintf(stderr,
                     "ISOMR_CALL_SESS regnat n=%llu tp=0x%llx "
                     "fn=%.*s%.*s nargs=%zu",
                     (unsigned long long)n_rn,
                     (unsigned long long)*thread_pointer,
                     (int)name.size(), name.data(),
                     (int)signature.size(), signature.data(),
                     arguments.size());
        for (std::size_t ai = 0; ai < arguments.size() && ai < 6; ++ai)
            std::fprintf(stderr, " a%zu=%llx", ai,
                         (unsigned long long)arguments[ai].bits[0]);
        std::fprintf(stderr, "\n");
        std::fflush(stderr);
    }
    // Observe the process-wide exit flag so a guest exit()/abort() inside a
    // registered-native call halts this session instead of returning to the
    // guest (where _exit must not return). The per-thread-pointer session is
    // cached so reflective natives (Method.invoke) don't rebuild a 1 MiB
    // session per call.
    return CallEntryOnAttachedSession(*thread_pointer, function, arguments,
                                      result, error);
}

bool Aarch64ProfileRuntime::CallAddressOnAttachedThread(
    std::uint64_t function,
    const std::vector<Aarch64CallArgument>& arguments,
    Aarch64CallResult* result, std::string* error) {
    if (!Loaded() || runtime_ == nullptr || modules_ == nullptr ||
        exclusive_monitor_ == nullptr) {
        SetError(error,
                 "profile runtime is not initialized for attached-thread calls");
        return false;
    }
    if (function == 0) {
        SetError(error, "attached-thread call target is null");
        return false;
    }
    if (Owner()) {
        if (main_session_ == nullptr) {
            SetError(error, "profile runtime main session is unavailable");
            return false;
        }
        InstallDiagnostics(main_session_.get());
        return main_session_->CallEntry(function, arguments, result, error);
    }
    const std::optional<std::uint64_t> thread_pointer =
        runtime_->thread_state().CurrentErrnoAddress();
    if (!thread_pointer || !runtime_->jni().CurrentEnvironmentAddress()) {
        SetError(error,
                 "profile runtime secondary calling thread is not attached");
        return false;
    }
    // Reuse the per-thread-pointer attached-call session so each call does
    // not rebuild a 1 MiB guest stack + Dynarmic jit state.
    return CallEntryOnAttachedSession(*thread_pointer, function, arguments,
                                      result, error);
}

std::shared_ptr<Aarch64GuestSession>
Aarch64ProfileRuntime::CreateAttachedCallSession(std::uint64_t thread_pointer,
                                                 bool register_session,
                                                 std::string* error) {
    Aarch64GuestProcessExitCancellation process_exit_cancellation;
    BionicThreads* threads = &runtime_->threads();
    process_exit_cancellation.requested = [threads] {
        return threads->process_exit_requested();
    };
    process_exit_cancellation.observed = [] {};
    std::unique_ptr<Aarch64GuestSession> created =
        Aarch64GuestSession::Create(
            exclusive_monitor_.get(), modules_.get(), &runtime_->imports(),
            &runtime_->heap(), thread_pointer, config_.stack_size,
            config_.instruction_budget, error, config_.memory_capture, {},
            std::move(process_exit_cancellation));
    if (!created) return nullptr;
    std::shared_ptr<Aarch64GuestSession> session(std::move(created));
    InstallDiagnostics(session.get());
    if (register_session)
        RegisterSignalSession(kCallSessionKeyBase | thread_pointer, session);
    return session;
}

bool Aarch64ProfileRuntime::CallEntryOnAttachedSession(
    std::uint64_t thread_pointer, std::uint64_t function,
    const std::vector<Aarch64CallArgument>& arguments,
    Aarch64CallResult* result, std::string* error) {
    return WithSession(profile_.get(), thread_pointer, true,
        [&](bool primary) {
            return CreateAttachedCallSession(thread_pointer, primary, error);
        },
        [&](Aarch64GuestSession* session) {
            InstallDiagnostics(session);
            return session->CallEntry(function, arguments, result, error);
        });
}

bool Aarch64ProfileRuntime::CallDependencyJniOnLoads(std::string* error) {
    if (!Loaded() || !Owner() || !main_session_) {
        SetError(error, "dependency JNI_OnLoad needs a loaded profile on its owner thread");
        return false;
    }
    if (runtime_ == nullptr || runtime_->jni().vm_address() == 0) {
        SetError(error, "profile JavaVM is unavailable");
        return false;
    }
    // Explicit legacy compatibility profiles request eager JNI initialization
    // before the root initializers. This is not Android's direct NativeActivity
    // loading protocol or a general implementation of Java's class loader.
    std::array<std::uint64_t, 8> arguments{};
    arguments[0] = runtime_->jni().vm_address();
    // For this explicit compatibility convention, honor each requested result.
    const auto images = modules_->LoadedModulesRootFirst();
    // The root has its own CallJniOnLoad, independent of its filename.
    for (std::size_t i = 1; i < images.size(); ++i) {
        const auto& loaded = images[i];
        const auto function =
            loaded.image ? loaded.image->FindExport("JNI_OnLoad") : std::nullopt;
        if (!function) continue;
        std::uint64_t version = 0;
        std::string call_error;
        InstallDiagnostics(main_session_.get());
        const bool call_ok = main_session_ != nullptr &&
            main_session_->Call(*function, arguments, &version,
                                &call_error);
        if (!call_ok) {
            SetError(error, "dependency JNI_OnLoad failed in " +
                                loaded.name + ": " + call_error);
            return false;
        }
        if (!AcceptLibraryVersion(version, loaded.name, error)) return false;
        std::fprintf(stdout,
            "ISOMR_CTR_ENTRY stage=dependency-jni-on-load result=pass module=%s version=0x%08llx\n",
            loaded.name.c_str(), (unsigned long long)version);
    }
    return true;
}

bool Aarch64ProfileRuntime::CallJniOnLoad(std::uint64_t* version,
                                          std::string* error) {
    if (runtime_ == nullptr || runtime_->jni().vm_address() == 0) {
        SetError(error, "profile JavaVM is unavailable");
        return false;
    }
    // Android invokes the dlopen'd library's own JNI_OnLoad. load_order_
    // finishes dependencies before the root, so name-wide lookup can shadow
    // the root's export with a dependency's (libNimble shadowed libpvz).
    const std::optional<std::uint64_t> function =
        Loaded() && modules_ != nullptr
            ? modules_->FindRootExport("JNI_OnLoad")
            : std::nullopt;
    if (!function) {
        SetError(error, "root library does not export JNI_OnLoad");
        return false;
    }
    std::array<std::uint64_t, 8> arguments{};
    arguments[0] = runtime_->jni().vm_address();
    std::uint64_t raw = 0;
    if (!Call(*function, arguments, &raw, error) ||
        !AcceptLibraryVersion(raw, "root library", error)) return false;
    if (version != nullptr) *version = static_cast<std::uint32_t>(raw);
    return true;
}

bool Aarch64ProfileRuntime::SetMainInstructionBudgetForNextCall(
    std::uint64_t instruction_budget, std::string* error) {
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    return main_session_->SetInstructionBudgetForNextCall(
        instruction_budget, error);
}

bool Aarch64ProfileRuntime::SetMainOwnerThreadInterSliceCallback(
    std::uint64_t slice_instruction_budget,
    Aarch64OwnerThreadInterSliceCallback callback,
    std::string* error) {
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    return main_session_->SetOwnerThreadInterSliceCallback(
        slice_instruction_budget, std::move(callback), error);
}

bool Aarch64ProfileRuntime::SetMainOwnerThreadInterSliceBudgetForNextSlice(
    std::uint64_t slice_instruction_budget, std::string* error) {
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    return main_session_->SetOwnerThreadInterSliceBudgetForNextSlice(
        slice_instruction_budget, error);
}

void Aarch64ProfileRuntime::ClearMainOwnerThreadInterSliceCallback() {
    if (main_session_ != nullptr)
        main_session_->ClearOwnerThreadInterSliceCallback();
}

bool Aarch64ProfileRuntime::SetMainOwnerThreadExecutionBreakpoint(
    std::uint64_t guest_address,
    Aarch64OwnerThreadExecutionBreakpointCallback callback,
    std::string* error) {
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    return main_session_->SetOwnerThreadExecutionBreakpoint(
        guest_address, std::move(callback), error);
}

void Aarch64ProfileRuntime::ClearMainOwnerThreadExecutionBreakpoint() {
    if (main_session_ != nullptr)
        main_session_->ClearOwnerThreadExecutionBreakpoint();
}

bool Aarch64ProfileRuntime::AddMainOwnerThreadExecutionBreakpoint(
    std::uint64_t guest_address,
    Aarch64OwnerThreadExecutionBreakpointCallback callback,
    std::string* error) {
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    return main_session_->AddOwnerThreadExecutionBreakpoint(
        guest_address, std::move(callback), error);
}

void Aarch64ProfileRuntime::RemoveMainOwnerThreadExecutionBreakpoint(
    std::uint64_t guest_address) {
    if (main_session_ != nullptr)
        main_session_->RemoveOwnerThreadExecutionBreakpoint(guest_address);
}

bool Aarch64ProfileRuntime::CaptureMainGuestPcTelemetrySample(
    Aarch64GuestCallTelemetry* telemetry, std::string* error) const {
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    return main_session_->CaptureGuestPcTelemetrySample(telemetry, error);
}

bool Aarch64ProfileRuntime::SetMainCallTelemetryEnabled(
    bool enabled, std::string* error) {
    return SetMainCallTelemetryMode(
        enabled ? Aarch64CallTelemetryMode::kFull
                : Aarch64CallTelemetryMode::kOff,
        error);
}

bool Aarch64ProfileRuntime::SetMainCallTelemetryMode(
    Aarch64CallTelemetryMode mode, std::string* error) {
    if (mode != Aarch64CallTelemetryMode::kOff &&
        mode != Aarch64CallTelemetryMode::kEnvelope &&
        mode != Aarch64CallTelemetryMode::kFull &&
        mode != Aarch64CallTelemetryMode::kSvcCategory) {
        SetError(error, "profile runtime call telemetry mode is invalid");
        return false;
    }
    if (!Step(ARMR_PROFILE_MAIN, error) || !main_session_) return false;
    main_session_->SetCallTelemetryMode(mode);
    return true;
}

Aarch64GuestCallTelemetry Aarch64ProfileRuntime::last_call_telemetry() const {
    return main_session_ != nullptr
               ? main_session_->last_call_telemetry()
               : Aarch64GuestCallTelemetry{};
}

NanosleepCallsiteTelemetryToken
Aarch64ProfileRuntime::BeginNanosleepCallsiteTelemetry() noexcept {
    return runtime_ != nullptr
               ? runtime_->time().BeginNanosleepCallsiteTelemetry()
               : NanosleepCallsiteTelemetryToken{};
}

NanosleepCallsiteTelemetrySnapshot
Aarch64ProfileRuntime::EndNanosleepCallsiteTelemetry(
    NanosleepCallsiteTelemetryToken token) noexcept {
    return runtime_ != nullptr
               ? runtime_->time().EndNanosleepCallsiteTelemetry(token)
               : NanosleepCallsiteTelemetrySnapshot{};
}

std::optional<Aarch64ProfileRuntime::ResolvedGuestCodeAddress>
Aarch64ProfileRuntime::ResolveGuestCodeAddress(
    std::uint64_t guest_address) const {
    if (modules_ == nullptr) return std::nullopt;
    const std::optional<Elf64ResolvedCodeAddress> resolved =
        modules_->ResolveCodeAddress(guest_address);
    if (!resolved) return std::nullopt;
    return ResolvedGuestCodeAddress{resolved->module, resolved->offset};
}

std::optional<std::uint64_t> Aarch64ProfileRuntime::GuestModuleBase(
    std::string_view basename) const {
    if (modules_ == nullptr) return std::nullopt;
    const Elf64Image* image = modules_->FindModuleByBasename(basename);
    if (image == nullptr) return std::nullopt;
    return image->guest_base();
}

bool Aarch64ProfileRuntime::ResolveGuestModuleCodeOffset(
    std::string_view module, std::uint64_t module_offset,
    std::span<const std::uint32_t> expected,
    std::uint64_t* guest_address, std::string* error) const {
    constexpr std::size_t kMaximumExpectedInstructions = 32;
    if (modules_ == nullptr || guest_address == nullptr || expected.empty() ||
        expected.size() > kMaximumExpectedInstructions ||
        module_offset > (std::numeric_limits<std::uint64_t>::max)() -
                            expected.size_bytes()) {
        SetError(error, "profile module code-offset request is invalid");
        return false;
    }
    const Elf64Image* image = nullptr;
    if (module.empty()) {
        const std::vector<Elf64LoadedModule> loaded =
            modules_->LoadedModulesRootFirst();
        if (!loaded.empty()) image = loaded.front().image;
    } else {
        image = modules_->FindModuleByBasename(module);
    }
    if (image == nullptr ||
        module_offset > (std::numeric_limits<std::uint64_t>::max)() -
                            image->guest_base()) {
        SetError(error, "profile module code-offset target is unavailable");
        return false;
    }
    const std::uint64_t resolved = image->guest_base() + module_offset;
    if (resolved > (std::numeric_limits<std::uint64_t>::max)() -
                       expected.size_bytes()) {
        SetError(error, "profile module code-offset target is unavailable");
        return false;
    }
    std::array<std::uint32_t, kMaximumExpectedInstructions> actual{};
    if (!image->ReadCode(resolved, actual.data(), expected.size_bytes()) ||
        !std::equal(expected.begin(), expected.end(), actual.begin())) {
        SetError(error, "profile module code-offset signature mismatch");
        return false;
    }
    *guest_address = resolved;
    return true;
}

std::optional<std::uint64_t> Aarch64ProfileRuntime::ScanModuleCode(
    std::string_view module, std::span<const std::uint8_t> pattern,
    std::span<const std::uint8_t> mask,
    std::size_t* match_count) const {
    if (match_count != nullptr) *match_count = 0;
    if (modules_ == nullptr || pattern.empty() ||
        pattern.size() != mask.size()) {
        return std::nullopt;
    }
    const Elf64Image* image = nullptr;
    if (module.empty()) {
        const std::vector<Elf64LoadedModule> loaded =
            modules_->LoadedModulesRootFirst();
        if (!loaded.empty()) image = loaded.front().image;
    } else {
        image = modules_->FindModuleByBasename(module);
    }
    if (image == nullptr) return std::nullopt;
    std::optional<std::uint64_t> first;
    for (const Elf64Segment& segment : image->segments()) {
        if ((segment.flags & kElfSegmentExecute) == 0 ||
            segment.memory_size < pattern.size()) {
            continue;
        }
        const std::optional<std::uint64_t> start_opt =
            image->GuestAddress(segment.virtual_address);
        if (!start_opt) continue;
        const std::uint64_t start = *start_opt;
        std::vector<std::uint8_t> bytes(segment.memory_size);
        if (!image->ReadCode(start, bytes.data(), segment.memory_size))
            continue;
        const std::size_t limit = segment.memory_size - pattern.size();
        for (std::size_t i = 0; i <= limit; ++i) {
            bool match = true;
            for (std::size_t j = 0; j < pattern.size(); ++j) {
                if (mask[j] != 0 && bytes[i + j] != pattern[j]) {
                    match = false;
                    break;
                }
            }
            if (!match) continue;
            if (!first) first = start + i;
            if (match_count != nullptr) ++*match_count;
            if (match_count == nullptr) return first;
        }
    }
    return first;
}

bool Aarch64ProfileRuntime::Shutdown(std::string* error,
                                     Aarch64ProfileShutdownMode mode) {
    if (mode != Aarch64ProfileShutdownMode::kGuestProcessExit &&
        mode != Aarch64ProfileShutdownMode::kRunGuestFinalizers) {
        SetError(error, "profile runtime shutdown mode is invalid");
        return false;
    }
    if (runtime_ == nullptr || !Owner()) {
        SetError(error, "profile runtime shutdown belongs to its load thread");
        return false;
    }
    const bool process_exit = mode == Aarch64ProfileShutdownMode::kGuestProcessExit;
    auto stage = armr_profile_shutdown_stage(profile_.get(), process_exit, 0);
    auto commit = [&](ArmrProfileShutdownStage next) {
        stage = armr_profile_shutdown_stage(profile_.get(), process_exit, next);
        if (stage == static_cast<std::uint32_t>(next)) return true;
        SetError(error, "profile shutdown stage could not be committed");
        return false;
    };
    if (stage > ARMR_PROFILE_DETACHED ||
        (stage != ARMR_PROFILE_DETACHED && !main_attached_)) {
        SetError(error, "profile runtime is not available for this shutdown mode");
        return false;
    }
    if (stage == ARMR_PROFILE_ACTIVE) {
        if ((runtime_->threads().thread_count() != 0 ||
             runtime_->threads().active_count() != 0) &&
            mode == Aarch64ProfileShutdownMode::kGuestProcessExit) {
            // A guest _exit leaves workers halted at their cancellation
            // boundaries but still registered; cancel and reap them here.
            constexpr std::chrono::seconds kWorkerShutdownTimeout{10};
            BionicThreads::ProcessExitWorkerCleanup worker_cleanup;
            if (!runtime_->threads().CancelAndReapWorkersForProcessExit(
                    [this] {
                        return runtime_->sync()
                            .BeginProcessExit();
                    },
                    kWorkerShutdownTimeout, &worker_cleanup, error)) {
                // A worker deep in one JIT run cannot observe its cancellation
                // flag until the run returns. The process is exiting anyway, so
                // report the residue and continue teardown rather than fail.
                std::fprintf(stderr,
                             "ISOMR_PROCESS_EXIT_WORKER_RESIDUE "
                             "requested=%zu observed=%zu woken=%zu reaped=%zu\n",
                             worker_cleanup.cancellation_requests,
                             worker_cleanup.cancellation_observed,
                             worker_cleanup.blocked_calls_woken,
                             worker_cleanup.workers_reaped);
                if (error != nullptr) error->clear();
            }
        }
        if ((runtime_->threads().thread_count() != 0 ||
             runtime_->threads().active_count() != 0) &&
            mode != Aarch64ProfileShutdownMode::kGuestProcessExit) {
            SetError(error, "profile runtime still has active guest threads");
            return false;
        }
        if (!Step(process_exit ? ARMR_PROFILE_EXIT : ARMR_PROFILE_FINALIZE, error) ||
            !commit(ARMR_PROFILE_FINALIZED)) return false;
    }
    if (stage == ARMR_PROFILE_FINALIZED) {
        if (process_exit) {
            std::size_t discarded_handles = 0;
            if (!runtime_->dynamic_loader().DiscardHandlesForProcessExit(
                    &discarded_handles, error)) return false;
            (void)runtime_->tls().DiscardCurrentThreadDestructors();
        }
        // Finalizers retired. Join the shared callback worker before detaching.
        runtime_->QuiesceAAudioForExit();
        main_session_.reset();
        if (!commit(ARMR_PROFILE_QUIESCED)) return false;
    }
    if (stage == ARMR_PROFILE_QUIESCED) {
        if (!runtime_->DetachCurrentThread(error)) return false;
        main_attached_ = false;
        if (!commit(ARMR_PROFILE_DETACHED)) return false;
    }
    // Ordinary Bionic shutdown can refuse while another real thread owns
    // guest storage. A later call retries only this stage, not guest code.
    if (!runtime_->Shutdown(error) || !commit(ARMR_PROFILE_FINISHED)) return false;
    return true;
}

std::size_t Aarch64ProfileRuntime::module_count() const {
    return modules_ != nullptr ? modules_->size() : 0;
}
std::size_t Aarch64ProfileRuntime::import_count() const {
    return runtime_ != nullptr ? runtime_->imports().size() : 0;
}
std::size_t Aarch64ProfileRuntime::initializer_count() const {
    return armr_profile_query(profile_.get(), ARMR_PROFILE_INITIALIZER_COUNT);
}

void Aarch64ProfileRuntime::RegisterSignalSession(
    std::uint64_t thread_handle,
    const std::shared_ptr<Aarch64GuestSession>& session) {
    if (thread_handle == 0 || session == nullptr) return;
    {
        static bool first = true;
        if (first) {
            first = false;
            const bool en = host::EnvSet("ISOMR_PC_SAMPLE");
            std::fprintf(stderr,
                         "RSS first-register handle=0x%llx pcsample-env=%d\n",
                         (unsigned long long)thread_handle, (int)en);
        }
    }
    static const bool trace = [] {
        return host::EnvSet("ISOMR_CTR_TRACE");
    }();
    if (trace)
        std::fprintf(stderr, "RSS register key=0x%llx session=%p\n",
                     (unsigned long long)thread_handle, (void*)session.get());
    EnsurePcSampler();
    const std::lock_guard lock(signal_sessions_mutex_);
    signal_sessions_[thread_handle] = session;
}

void Aarch64ProfileRuntime::EnsurePcSampler() {
    if (pc_sampler_started_) return;
    static const bool enabled = [] {
        return host::EnvFlag("ISOMR_PC_SAMPLE");
    }();
    if (!enabled) return;
    pc_sampler_started_ = true;
    pc_sampler_thread_ = std::thread([this] { PcSamplerLoop(); });
    std::fprintf(stderr, "PC_SAMPLE sampler started\n");
}

void Aarch64ProfileRuntime::PcSamplerLoop() {
    auto next_dump = std::chrono::steady_clock::now() +
                     std::chrono::seconds(15);
    while (!pc_sampler_stop_.load(std::memory_order_relaxed)) {
        std::vector<std::shared_ptr<Aarch64GuestSession>> sessions;
        {
            const std::lock_guard lock(signal_sessions_mutex_);
            sessions.reserve(signal_sessions_.size() + 1);
            for (const auto& entry : signal_sessions_) {
                if (std::shared_ptr<Aarch64GuestSession> s = entry.second.lock())
                    sessions.push_back(std::move(s));
            }
            if (main_session_ != nullptr)
                sessions.push_back(std::shared_ptr<Aarch64GuestSession>(
                    std::shared_ptr<void>(), main_session_.get()));
        }
        std::vector<std::tuple<const Aarch64GuestSession*, std::uint64_t,
                               std::uint64_t>>
            per_session;
        for (const auto& s : sessions) {
            const std::uint64_t pc = s->program_counter();
            per_session.emplace_back(s.get(), s->instructions_executed(), pc);
            // Only count PCs executing guest code. Parked/syscall threads sit
            // at the halt sentinel (0x7ffffffff...) or the import stub
            // (0x680000000...). Guest code lives in the loaded-module range.
            if (pc >= 0x4000000000ull && pc < 0x6000000000ull) {
                const std::lock_guard lock(pc_sampler_mutex_);
                ++pc_sampler_hist_[pc];
                ++pc_sampler_total_;
            }
        }
        if (std::chrono::steady_clock::now() >= next_dump) {
            next_dump = std::chrono::steady_clock::now() +
                        std::chrono::seconds(15);
            std::vector<std::pair<std::uint64_t, std::uint64_t>> top;
            {
                const std::lock_guard lock(pc_sampler_mutex_);
                top.assign(pc_sampler_hist_.begin(), pc_sampler_hist_.end());
            }
            std::sort(top.begin(), top.end(),
                      [](const auto& a, const auto& b) {
                          return a.second > b.second;
                      });
            std::ostringstream out;
            out << "PC_SAMPLE total=" << pc_sampler_total_;
            const std::size_t n = std::min<std::size_t>(top.size(), 24);
            for (std::size_t i = 0; i < n; ++i) {
                const std::uint64_t pc = top[i].first;
                std::string where;
                if (modules_ != nullptr) {
                    if (const auto r = modules_->ResolveCodeAddress(pc)) {
                        std::ostringstream o;
                        o << r->module << "+0x" << std::hex << r->offset;
                        where = o.str();
                    }
                }
                if (where.empty()) {
                    std::ostringstream o;
                    o << "pc0x" << std::hex << pc;
                    where = o.str();
                }
                out << " [" << where << "]=" << std::dec << top[i].second;
            }
            std::sort(per_session.begin(), per_session.end(),
                      [](const auto& a, const auto& b) {
                          return std::get<1>(a) > std::get<1>(b);
                      });
            out << " |INSTR|";
            for (std::size_t i = 0;
                 i < per_session.size() && i < 8; ++i) {
                const std::uint64_t spc = std::get<2>(per_session[i]);
                std::string swhere;
                if (modules_ != nullptr) {
                    if (const auto r = modules_->ResolveCodeAddress(spc)) {
                        std::ostringstream o;
                        o << r->module << "+0x" << std::hex << r->offset;
                        swhere = o.str();
                    }
                }
                if (swhere.empty()) {
                    std::ostringstream o;
                    o << "0x" << std::hex << spc;
                    swhere = o.str();
                }
                out << " [" << swhere << "]=" << std::dec
                    << std::get<1>(per_session[i]);
            }
            out << " |GINSTR|=" << g_armr_instructions_executed.load(
                std::memory_order_relaxed);
            std::fprintf(stderr, "%s\n", out.str().c_str());
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(3));
    }
}

std::shared_ptr<Aarch64GuestSession>
Aarch64ProfileRuntime::LookupSignalSession(
    std::uint64_t thread_handle) const {
    const std::lock_guard lock(signal_sessions_mutex_);
    const auto found = signal_sessions_.find(thread_handle);
    return found != signal_sessions_.end() ? found->second.lock() : nullptr;
}

bool Aarch64ProfileRuntime::HaltSignalSession(std::uint64_t thread_handle) {
    std::shared_ptr<Aarch64GuestSession> session =
        LookupSignalSession(thread_handle);
    if (session == nullptr)
        session = LookupSignalSession(kCallSessionKeyBase | thread_handle);
    if (session == nullptr) return false;
    session->RequestHalt();
    return true;
}

std::string Aarch64ProfileRuntime::DescribeWorkerGuestPcs() const {
    std::vector<std::pair<std::uint64_t, std::shared_ptr<Aarch64GuestSession>>>
        sessions;
    {
        const std::lock_guard lock(signal_sessions_mutex_);
        sessions.reserve(signal_sessions_.size() + 1);
        for (const auto& entry : signal_sessions_) {
            if (std::shared_ptr<Aarch64GuestSession> session =
                    entry.second.lock())
                sessions.emplace_back(entry.first, std::move(session));
        }
    }
    if (main_session_ != nullptr) {
        sessions.emplace_back(0, std::shared_ptr<Aarch64GuestSession>(
                                     std::shared_ptr<void>(),
                                     main_session_.get()));
    }
    std::sort(sessions.begin(), sessions.end(),
              [](const auto& left, const auto& right) {
                  return left.first < right.first;
              });
    std::ostringstream out;
    out << "count" << sessions.size();
    for (const auto& entry : sessions) {
        const std::uint64_t pc = entry.second->program_counter();
        out << "|handle0x" << std::hex << entry.first << "-pc0x" << pc
            << std::dec;
        if (modules_ != nullptr) {
            const auto resolved = modules_->ResolveCodeAddress(pc);
            if (resolved)
                out << "-at" << resolved->module << "+0x" << std::hex
                    << resolved->offset << std::dec;
        }
        if (runtime_ != nullptr) {
            const auto import_name =
                runtime_->imports().NameForStubAddress(pc);
            if (import_name) out << "-import:" << *import_name;
        }
        out << "-x0=0x" << std::hex << entry.second->register_value(0)
            << "-x1=0x" << entry.second->register_value(1)
            << "-x2=0x" << entry.second->register_value(2)
            << "-x3=0x" << entry.second->register_value(3)
            << "-x4=0x" << entry.second->register_value(4)
            << "-x8=0x" << entry.second->register_value(8)
            << "-x19=0x" << entry.second->register_value(19)
            << "-x20=0x" << std::hex << entry.second->register_value(20)
            << "-x21=0x" << entry.second->register_value(21)
            << "-lr=0x" << entry.second->register_value(30)
            << "-fp=0x" << entry.second->register_value(29) << std::dec;
        if (modules_ != nullptr) {
            const auto caller = modules_->ResolveCodeAddress(
                entry.second->register_value(30));
            if (caller)
                out << "-caller=" << caller->module << "+0x" << std::hex
                    << caller->offset << std::dec;
        }
        // Walk the guest frame chain for threads parked outside the job
        // pool wait (libunity+0xec00c0) to expose the full call chain.
        const bool pool_wait = entry.second->register_value(30) ==
                               (0x4100000000ull + 0xec00c0ull);
        if (modules_ != nullptr && runtime_ != nullptr && !pool_wait) {
            std::uint64_t fp = entry.second->register_value(29);
            out << "-bt=";
            for (int depth = 0; depth < 10 && fp != 0; ++depth) {
                std::uint64_t saved_fp = 0, saved_lr = 0;
                auto& space = runtime_->address_space();
                if (!space.Read(fp, &saved_fp, sizeof(saved_fp)) ||
                    !space.Read(fp + 8, &saved_lr, sizeof(saved_lr)))
                    break;
                const auto frame = modules_->ResolveCodeAddress(saved_lr);
                if (frame)
                    out << frame->module << "+0x" << std::hex << frame->offset
                        << std::dec << ",";
                else
                    out << "0x" << std::hex << saved_lr << std::dec << ",";
                if (saved_fp <= fp) break;
                fp = saved_fp;
            }
            // Leaf-style frames leave no fp chain; scan the live stack for
            // words that resolve to code — a best-effort caller list for
            // threads parked inside imports (cond_wait/futex/sleep).
            const std::uint64_t sp = entry.second->stack_pointer();
            if (sp != 0) {
                out << "-ss=";
                std::size_t found = 0;
                for (std::size_t index = 0; index < 256 && found < 12;
                     ++index) {
                    std::uint64_t word = 0;
                    if (!runtime_->address_space().Read(
                            sp + index * sizeof(word), &word, sizeof(word)))
                        break;
                    const auto site = modules_->ResolveCodeAddress(word);
                    if (!site) continue;
                    ++found;
                    out << site->module << "+0x" << std::hex << site->offset
                        << std::dec << ",";
                }
            }
        }
    }
    return out.str();
}

}  // namespace isomr
