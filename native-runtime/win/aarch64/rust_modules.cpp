#include "rust_modules.h"

#include "rust_files.h"
#include "bionic_tls.h"
#include "bionic_sync.h"
#include "bionic_threads.h"
#include "bionic_thread_state.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "guest_thread_stack.h"
#include "host_platform.h"
#include "guest_jni.h"
#include "import_registry.h"

#include <array>
#include <cstddef>
#include <cstdio>
#include <optional>
#include <string_view>
#include <utility>
#include <vector>

namespace isomr {
namespace {

using Registers = Aarch64ImportRegistry::Registers;

// Rust reads and writes the leading fields of Registers in place.
static_assert(offsetof(ArmrRtRegisters, general) ==
              offsetof(Registers, general));
static_assert(offsetof(ArmrRtRegisters, vector) ==
              offsetof(Registers, vector));
static_assert(offsetof(ArmrRtRegisters, platform_register) ==
              offsetof(Registers, platform_register));
static_assert(offsetof(ArmrRtRegisters, callee_saved_general) ==
              offsetof(Registers, callee_saved_general));
static_assert(offsetof(ArmrRtRegisters, callee_saved_vector) ==
              offsetof(Registers, callee_saved_vector));
static_assert(offsetof(ArmrRtRegisters, stack_pointer) ==
              offsetof(Registers, stack_pointer));

constexpr std::uint64_t kPageSize = 4096;
constexpr std::uint64_t kProtRead = 1;
constexpr std::uint64_t kProtWrite = 2;
constexpr std::uint64_t kProtExec = 4;

// An executable page is always readable on AArch64.
bool Readable(std::uint64_t protection) {
    return (protection & (kProtRead | kProtExec)) != 0;
}

// Receives the message of a failed Rust call.
class ErrorBuffer {
public:
    char* data() { return text_.data(); }
    std::size_t size() const { return text_.size(); }
    // Passes on the outcome of the call and, when it failed, its message.
    bool Finish(int outcome, std::string* error) const {
        if (error != nullptr && (outcome == 0 || text_[0] != '\0')) *error = text_.data();
        return outcome != 0;
    }

private:
    std::array<char, 512> text_{};
};

ArmrRtRegisters* Raw(Registers* registers) {
    return reinterpret_cast<ArmrRtRegisters*>(registers);
}

bool DispatchRust(const ArmrRtRuntime* runtime, std::size_t index,
                  Registers* registers, std::string* error) {
    ErrorBuffer message;
    std::uint64_t duration = UINT64_MAX;
    int result = 0;
    if (registers->raw_kernel_syscall) {
        std::size_t length=0;
        const char* name=armr_rt_import_name(index,&length);
        if (!name || std::string_view(name,length)!="syscall") {
            if (error) *error="raw kernel syscall reached a non-syscall Rust import";
            return false;
        }
        result=armr_rt_raw_syscall(runtime,Raw(registers),&duration,message.data(),message.size());
    } else {
        result=armr_rt_call(runtime,index,Raw(registers),&duration,message.data(),message.size());
    }
    const bool ok = message.Finish(result,error);
    if (ok && duration != UINT64_MAX)
        registers->nanosleep_requested_duration_diagnostic.Publish(duration);
    return ok;
}

}  // namespace

struct RustHost::Access {
    static void Annotate(void* context, uint64_t address, uint64_t lr,
                         uint64_t fp, uint64_t sp) {
        auto& host = Self(context);
        if (host.heap_) host.heap_->AnnotateAllocationFromGuest(
            address, lr, fp, sp, host.registry_);
    }
    static RustHost& Self(void* context) {
        return *static_cast<RustHost*>(context);
    }
    static std::uint64_t SystemQuery(std::uint32_t key) {
        if (key == 1) return host::ProcessAffinityMask();
        if (key == 2) return host::AvailableProcessorCount();
        if (key == 3) return host::CurrentProcessorNumber();
        host::MemoryStatus status;
        return host::QueryMemoryStatus(&status) ? status.total_physical : 0;
    }
    static int RequestExit(void* context, int code) {
        auto* manager = Self(context).manager_;
        if (!manager) return 0;
        manager->RequestProcessExit(code);
        return 1;
    }
    static const ArmrWorkers* Workers(void* context) {
        auto* manager = Self(context).manager_;
        return manager ? manager->get() : nullptr;
    }
    static const ArmrSync* Domain(void* context) {
        auto* sync = Self(context).sync_;
        return sync ? sync->get() : nullptr;
    }
    static int ValidAssetManager(void* context, std::uint64_t env,
                                 std::uint64_t object) {
        GuestJni* const jni = Self(context).jni_;
        return jni != nullptr && jni->IsCurrentEnvironmentReference(env) &&
               jni->IsModeledAssetManager(object);
    }
    static int Read(void* context, std::uint64_t address, std::uint8_t* to,
                    std::size_t size) {
        if (!Self(context).memory_)
            return Self(context).heap_ && Self(context).heap_->Read(address, to, size);
        return Self(context).memory_->Read(address, to, size) ? 1 : 0;
    }
    static int Write(void* context, std::uint64_t address,
                     const std::uint8_t* from, std::size_t size) {
        if (!Self(context).memory_)
            return Self(context).heap_ && Self(context).heap_->Write(address, from, size);
        return Self(context).memory_->Write(address, from, size) ? 1 : 0;
    }
    static int Writable(void* context, std::uint64_t address,
                        std::size_t size) {
        return Self(context).memory_->IsWritableRange(address, size) ? 1 : 0;
    }
    static int Copy(void* context, std::uint64_t to, std::uint64_t from,
                    std::size_t size) {
        std::string ignored;
        return Self(context).memory_->Copy(to, from, size, &ignored) ? 1 : 0;
    }
    static int Fill(void* context, std::uint64_t to, std::uint8_t value,
                    std::size_t size) {
        std::string ignored;
        return Self(context).memory_->Fill(to, value, size, &ignored) ? 1 : 0;
    }
    static std::uint64_t Allocate(void* context, std::uint64_t size,
                                  int zeroed) {
        GuestHeap* const heap = Self(context).heap_;
        if (heap == nullptr) return 0;
        if (!Self(context).memory_) {
            heap->SetAllocDebugTag("thread-errno");
            const auto storage = heap->Callocate(1, size);
            heap->SetAllocDebugTag(nullptr);
            return storage;
        }
        return zeroed != 0 ? heap->Callocate(1, size) : heap->Allocate(size);
    }
    static int Release(void* context, std::uint64_t address) {
        GuestHeap* const heap = Self(context).heap_;
        std::string ignored;
        return heap != nullptr && heap->Release(address, &ignored) ? 1 : 0;
    }
    static int SetErrno(void* context, int value) {
        BionicThreadState* const threads = Self(context).threads_;
        std::string ignored;
        return threads != nullptr && threads->SetCurrentErrno(value, &ignored)
                   ? 1
                   : 0;
    }
    static int ThreadId(void* context, std::uint32_t* id) {
        BionicThreadState* const threads = Self(context).threads_;
        const std::optional<std::uint32_t> current =
            threads != nullptr ? threads->CurrentGuestThreadId()
                               : std::nullopt;
        if (!current) return 0;
        *id = *current;
        return 1;
    }
    static std::uint64_t StackTop() {
        return g_guest_thread_stack_base + g_guest_thread_stack_size;
    }
    static void Describe(void* context, std::uint64_t address,
                         std::size_t size, ArmrRtText text,
                         void* text_context) {
        const std::string range =
            Self(context).memory_->DescribeRange(address, size);
        text(text_context, range.data(), range.size());
    }
    static std::uint64_t MapReserve(void* context, std::uint64_t size,
                                    std::uint64_t protection,
                                    std::uint64_t hint) {
        GuestHeap* const heap = Self(context).heap_;
        std::string ignored;
        return heap != nullptr
                   ? heap->ReserveMappingAligned(
                         size, kPageSize, Readable(protection),
                         (protection & kProtWrite) != 0, &ignored, hint)
                   : 0;
    }
    static int MapPrivateFile(void* context, std::uint64_t address,
                              std::uint64_t bytes, std::uint64_t offset,
                              int descriptor) {
        auto* heap = Self(context).heap_;
        return heap != nullptr &&
               heap->MapPrivateFile(address, bytes, offset, descriptor);
    }
    static int MapRelease(void* context, std::uint64_t address,
                          std::uint64_t size) {
        GuestHeap* const heap = Self(context).heap_;
        std::string ignored;
        return heap != nullptr &&
                       heap->ReleaseMappingRange(address, size, &ignored)
                   ? 1
                   : 0;
    }
    static int MapProtect(void* context, std::uint64_t address,
                          std::uint64_t size, std::uint64_t protection) {
        GuestHeap* const heap = Self(context).heap_;
        std::string ignored;
        if (heap == nullptr ||
            !heap->SetProtection(address, size, Readable(protection),
                                 (protection & kProtWrite) != 0, &ignored))
            return 0;
        heap->SetExecutable(address, size, (protection & kProtExec) != 0);
        return 1;
    }
    static int MapDiscard(void* context, std::uint64_t address,
                          std::uint64_t size) {
        GuestHeap* const heap = Self(context).heap_;
        std::string ignored;
        return heap != nullptr &&
                       heap->DiscardMappingRange(address, size, &ignored)
                   ? 1
                   : 0;
    }
    static void JniNotes(void* context, std::size_t limit, ArmrRtText text,
                         void* text_context) {
        const Aarch64ImportRegistry* const registry = Self(context).registry_;
        if (registry == nullptr) return;
        const std::string notes =
            registry->RecentJniNotesForCurrentThread(limit);
        text(text_context, notes.data(), notes.size());
    }
};

RustHost::RustHost(GuestHeap* heap, GuestAddressSpace* memory,
                   BionicThreadState* threads, BionicFileSystem* files, ArmrTls* tls, ArmrTime* time)
    : heap_(heap), memory_(memory), threads_(threads) {
    host_.heap = heap ? heap->get() : nullptr;
    host_.annotate = Access::Annotate;
    host_.threads = threads == nullptr ? nullptr : threads->get();
    host_.tls = tls;
    host_.time = time;
    host_.context = this;
    host_.system_query = Access::SystemQuery;
    host_.request_exit = Access::RequestExit;
    host_.sync_domain = Access::Domain;
    host_.read = Access::Read;
    host_.write = Access::Write;
    host_.writable = Access::Writable;
    host_.copy = Access::Copy;
    host_.fill = Access::Fill;
    host_.allocate = Access::Allocate;
    host_.release = Access::Release;
    host_.set_errno = Access::SetErrno;
    host_.thread_id = Access::ThreadId;
    host_.describe = Access::Describe;
    host_.files = files == nullptr ? nullptr : files->get();
    host_.stack_top = Access::StackTop;
    host_.stack_base = [] { return g_guest_thread_stack_base; };
    host_.workers = Access::Workers;
    host_.map_private_file = Access::MapPrivateFile;
    host_.map_reserve = Access::MapReserve;
    host_.map_release = Access::MapRelease;
    host_.map_protect = Access::MapProtect;
    host_.map_discard = Access::MapDiscard;
    host_.valid_asset_manager = Access::ValidAssetManager;
    host_.jni_notes = Access::JniNotes;
}

// The remaining native callers (JNI and syscall forwarding) share the
// same Rust descriptor table as guest imports, stdio and mappings.
BionicFileSystem::BionicFileSystem(
    GuestHeap* heap, GuestAddressSpace* memory, BionicThreadState* threads,
    std::vector<BionicFileMount> mounts, std::string cwd,
    std::size_t maximum_transfer, std::size_t maximum_path)
    : files_(armr_files_create(maximum_transfer, maximum_path), armr_files_destroy),
      host_(heap, memory, threads, this) {
    if (!files_) return;
    for (const auto& mount : mounts) {
        const auto root = host::PathToUtf8(mount.host_root);
        if (root.empty() || !armr_files_mount(files_.get(), mount.guest_prefix.c_str(),
                                               root.c_str(), mount.writable ? 1 : 0))
            return;
    }
    valid_ = armr_files_mount(files_.get(), cwd.c_str(), nullptr, 0) != 0;
}

BionicFileSystem::~BionicFileSystem() = default;

bool BionicFileSystem::ReleaseLocksForProcessExit(
    ProcessExitLockCleanup* cleanup, std::string* error) {
    std::size_t counts[2]{};
    if (armr_files_info(get(), 0, counts) == 0) {
        if (error != nullptr) *error = "file locks were not released";
        return false;
    }
    if (cleanup != nullptr) *cleanup = {counts[0], counts[1]};
    return true;
}

RustModules::RustModules(GuestHeap* heap, GuestAddressSpace* memory,
                         BionicThreadState* threads, BionicFileSystem* files, ArmrTls* tls, ArmrTime* time)
    : host_(heap, memory, threads, files, tls, time),
      runtime_(armr_rt_create(host_.get())) {}

bool RustModules::RegisterImports(Aarch64ImportRegistry* registry,
                                  std::string* error, GuestJni* jni,
                                  BionicSync* sync, BionicThreads* manager) {
    host_.set_process(sync, manager);
    if (registry == nullptr) return false;
    if (armr_rt_version() != ARMR_RT_VERSION) {
        if (error != nullptr)
            *error = "the Rust runtime modules are from another version";
        return false;
    }
    host_.set_registry(registry);
    host_.set_jni(jni);
    const ArmrRtRuntime* const runtime = runtime_.get();
    for (std::size_t index = 0; index < armr_rt_import_count(); ++index) {
        std::size_t size = 0;
        const char* const name = armr_rt_import_name(index, &size);
        if (!registry->Register(
                std::string(name, size),
                [runtime, index, is_poll=std::string_view(name,size)=="ALooper_pollOnce", registry](Registers* registers,
                                 std::string* dispatch_error) {
                    if (!DispatchRust(runtime,index,registers,dispatch_error)) return false;
                    if (is_poll && static_cast<std::int32_t>((*registers)[0])==-2) {
                        const auto cell=registry->ResolveCallable("__armr_private_android_frame_completed");
                        if (!cell) { if (dispatch_error) *dispatch_error="missing Android callback return cell"; return false; }
                        std::array<std::uint64_t,3> frame{};
                        std::array<std::uint64_t,5> fd{};
                        if (armr_rt_take_choreographer_frame(runtime,frame.data())) {
                            registers->frame_call={true,false,frame[0],frame[1],frame[2],*cell};
                        } else if (armr_rt_take_looper_fd_callback(runtime,fd.data())) {
                            registers->frame_call={true,false,fd[0],fd[1],fd[2],*cell,runtime,fd[3],fd[4]};
                        } else {
                            if (dispatch_error) *dispatch_error="poll callback missing owned guest record";
                            return false;
                        }
                    }
                    return true;
                },
                error,armr_rt_scalar_fp_inputs_v1(index)))
            return false;
    }
    // Resolve only during actual dispatch, after the registry is sealed.
    if (!registry->Register("__armr_private_android_frame_completed",
            [](Registers* r,std::string*) {r->frame_call.completed=true; return true;},
            error)) return false;
    for (std::size_t index = 0;; ++index) {
        const char* name = nullptr;
        std::size_t size = 0;
        std::uint64_t address = 0;
        ErrorBuffer message;
        if (!message.Finish(
                armr_rt_data_symbol(runtime, index, &name, &size, &address,
                                    message.data(), message.size()),
                error))
            return false;
        if (name == nullptr) return true;
        if (!registry->RegisterDataAddress(std::string(name, size), address,
                                           error))
            return false;
    }
}

std::size_t RustModules::manager_count() const {
    return armr_rt_asset_count(runtime_.get(), 1);
}

std::size_t RustModules::asset_count() const {
    return armr_rt_asset_count(runtime_.get(), 0);
}

bool RustModules::CopyBufferLocalOnly(std::uint64_t asset, std::size_t maximum_size,
                                      std::vector<std::uint8_t>* output,
                                      std::string* error) {
    if (output == nullptr || maximum_size == 0) {
        if (error != nullptr) *error = "local asset copy configuration is invalid";
        return false;
    }
    output->clear();
    struct Destination {
        const ArmrRtHost* host;
        std::vector<std::uint8_t>* bytes;
    } destination{host_.get(), output};
    // Rust holds the asset lock until the guest bytes have been copied.
    const auto receive = [](void* out, std::uint64_t address, std::size_t size) -> int {
        auto& target = *static_cast<Destination*>(out);
        try {
            target.bytes->resize(size);
            if (size == 0 || target.host->read(target.host->context, address,
                                               target.bytes->data(), size))
                return 1;
        } catch (...) {
            // No C++ exception may cross the Rust boundary.
        }
        target.bytes->clear();
        return 0;
    };
    ErrorBuffer message;
    return message.Finish(
        armr_rt_copy_asset(runtime_.get(), asset, maximum_size, receive,
                           &destination, message.data(), message.size()), error);
}

bool RustModules::RegisterProcessSymbols(Aarch64ImportRegistry* registry, std::string* error) {
    for (std::size_t index = 0;; ++index) {
        const char* name = nullptr;
        std::size_t size = 0;
        std::uint64_t address = 0;
        ErrorBuffer message;
        if (!message.Finish(armr_rt_process_data_symbol_v1(runtime_.get(),
                index, &name, &size, &address, message.data(), message.size()), error))
            return false;
        if (!name) return true;
        if (!registry->RegisterDataAddress(std::string(name,size),address,error)) return false;
    }
}
bool RustModules::ReleaseProcessSymbols(std::string* error) {
    ErrorBuffer message;
    return message.Finish(armr_rt_release_process_symbols_v1(runtime_.get(), message.data(), message.size()),error);
}

bool RustModules::Shutdown(std::string* error) {
    ErrorBuffer message;
    return message.Finish(
        armr_rt_shutdown(runtime_.get(), message.data(), message.size()),
        error);
}

std::size_t RustModules::locale_count() const {
    return armr_rt_locale_count(runtime_.get());
}

std::size_t RustModules::stream_count() const {
    return armr_rt_stream_count(runtime_.get());
}

std::size_t RustModules::mapping_count() const {
    return armr_rt_mapping_count(runtime_.get());
}

std::size_t RustModules::log_count() const {
    return armr_rt_log_count(runtime_.get());
}

std::size_t RustModules::finalizer_count() const {
    return armr_rt_finalizer_count(runtime_.get());
}

std::optional<ArmrRtFinalizer> RustModules::NextFinalizer() {
    ArmrRtFinalizer next{};
    if (armr_rt_finalizer_next(runtime_.get(), &next) == 0)
        return std::nullopt;
    return next;
}

bool RustModules::CompleteFinalizer(const ArmrRtFinalizer& done) {
    return armr_rt_finalizer_complete(runtime_.get(), &done) != 0;
}

std::size_t RustModules::DiscardFinalizers() {
    return armr_rt_finalizer_discard(runtime_.get());
}

}  // namespace isomr

namespace isomr {

// Some standalone native tests use small registries with fixed slot order.
bool RustModules::RegisterSubset(Aarch64ImportRegistry* registry, std::string* error,
                                 std::initializer_list<std::string_view> names) {
    if (!registry || armr_rt_version() != ARMR_RT_VERSION) return false;
    for (const auto name : names) {
        std::size_t index = 0;
        for (; index < armr_rt_import_count(); ++index) {
            std::size_t size = 0;
            const auto* candidate = armr_rt_import_name(index, &size);
            if (name == std::string_view(candidate, size)) break;
        }
        if (index == armr_rt_import_count() ||
            !registry->Register(std::string(name), [this, index](Registers* r, std::string* err) {
                return DispatchRust(runtime_.get(), index, r, err);
            }, error)) return false;
    }
    return true;
}

std::size_t RustModules::alternate_stack_count() const {
    return armr_rt_signal_count(runtime_.get(), 1);
}
std::size_t RustModules::action_count() const {
    return armr_rt_signal_count(runtime_.get(), 0);
}

BionicThreadState::BionicThreadState(GuestHeap* heap)
    : state_(armr_threads_create(), armr_threads_destroy),
      host_(heap, nullptr, nullptr, nullptr) {}

std::optional<std::uint64_t> BionicThreadState::Call(
    ArmrThreadOp op, std::uint64_t a, std::uint64_t b, std::string* error) const {
    ErrorBuffer message;
    std::uint64_t result = 0;
    if (!message.Finish(armr_threads_call(get(), host_.get(), op, a, b,
            &result, message.data(), message.size()), error)) return std::nullopt;
    return result;
}
bool BionicThreadState::AttachCurrentThread(std::string* error) {
    return Call(ARMR_ATTACH, 0, 0, error).has_value();
}
bool BionicThreadState::AttachCurrentThreadAt(std::uint64_t storage, std::string* error) {
    return Call(ARMR_ATTACH_AT, storage, 0, error).has_value();
}
bool BionicThreadState::DetachCurrentThread(std::string* error) {
    return DetachCurrentThread(true, error);
}
bool BionicThreadState::DetachCurrentThread(bool release, std::string* error) {
    const auto storage = Call(ARMR_DETACH, release, 0, error);
    if (!storage) return false;
    DetachObserver observer;
    {
        const std::lock_guard lock(mutex_);
        observer = detach_observer_;
    }
    if (observer) observer(*storage);
    return true;
}
void BionicThreadState::SetDetachObserver(DetachObserver observer) {
    const std::lock_guard lock(mutex_);
    detach_observer_ = std::move(observer);
}
std::optional<std::uint64_t> BionicThreadState::CurrentErrnoAddress() const {
    const auto addr = Call(ARMR_STORAGE);
    return addr == 0 ? std::nullopt : addr;
}
std::optional<std::uint32_t> BionicThreadState::CurrentGuestThreadId() const {
    const auto id = Call(ARMR_TID);
    if (!id || !*id) return std::nullopt;
    return static_cast<std::uint32_t>(*id);
}
std::optional<std::uint64_t> BionicThreadState::stack_guard() const {
    const auto guard = Call(ARMR_GUARD);
    return guard == 0 ? std::nullopt : guard;
}
bool BionicThreadState::IsAttachedStorage(std::uint64_t storage) const {
    return Call(ARMR_ATTACHED, storage).value_or(0) != 0;
}
bool BionicThreadState::SetGuestThreadNice(std::uint32_t id, int n, std::string* error) {
    return Call(ARMR_SET_NICE, id, static_cast<std::uint64_t>(n), error).has_value();
}
std::optional<int> BionicThreadState::GuestThreadNice(std::uint32_t id) const {
    const auto value = Call(ARMR_NICE, id);
    if (!value) return std::nullopt;
    return static_cast<int>(*value);
}
bool BionicThreadState::SetGuestThreadAffinity(std::uint32_t id, std::uintptr_t mask,
                                              std::uintptr_t* previous, std::string* error) {
    if (!previous) return false;
    const auto result = Call(ARMR_SET_AFFINITY, id, mask, error);
    if (!result) return false;
    *previous = *result;
    return true;
}
std::optional<std::uintptr_t> BionicThreadState::GuestThreadAffinity(std::uint32_t id) const {
    return Call(ARMR_AFFINITY, id);
}
bool BionicThreadState::SetCurrentErrno(std::int32_t n, std::string* error) {
    return Call(ARMR_SET_ERRNO, static_cast<std::uint64_t>(n), 0, error).has_value();
}
bool BionicThreadState::ReadCurrentErrno(std::int32_t* value, std::string* error) const {
    if (!value) return false;
    const auto result = Call(ARMR_ERRNO, 0, 0, error);
    if (!result) return false;
    *value = static_cast<std::int32_t>(*result);
    return true;
}
int BionicThreadState::SetCurrentThreadName(std::string_view name, std::string*) {
    return armr_thread_rename(get(), reinterpret_cast<const std::uint8_t*>(name.data()), name.size(), 0);
}
int BionicThreadState::SetCurrentJavaThreadName(std::string_view name, std::string*) {
    return armr_thread_rename(get(), reinterpret_cast<const std::uint8_t*>(name.data()), name.size(), 1);
}
std::optional<std::string> BionicThreadState::CurrentThreadName() const {
    const auto size = armr_thread_name(get(), nullptr, 0);
    if (size == SIZE_MAX) return std::nullopt;
    std::string name(size, '\0');
    if (armr_thread_name(get(), reinterpret_cast<std::uint8_t*>(name.data()), size) != size)
        return std::nullopt;
    return name;
}

BionicTls::BionicTls(BionicThreadState* threads, GuestAddressSpace* memory, std::size_t limit)
    : state_(armr_tls_create(limit, host::EnvFlag("ISOMR_TLS_TRACE")), armr_tls_destroy),
      host_(nullptr, memory, threads, nullptr) {}
std::uint64_t BionicTls::Call(ArmrTlsOp op, std::uint64_t a, std::uint64_t b) const {
    return armr_tls_call(get(), host_.get(), op, a, b);
}
int BionicTls::KeyCreate(std::uint64_t address, std::uint64_t destructor) {
    return static_cast<int>(Call(ARMR_TLS_CREATE, address, destructor));
}
int BionicTls::KeyDelete(std::uint32_t key) {
    return static_cast<int>(Call(ARMR_TLS_DELETE, key));
}
std::uint64_t BionicTls::GetSpecific(std::uint32_t key) const {
    return Call(ARMR_TLS_GET, key);
}
int BionicTls::SetSpecific(std::uint32_t key, std::uint64_t value) {
    return static_cast<int>(Call(ARMR_TLS_SET, key, value));
}
std::vector<BionicTlsDestructorCall> BionicTls::DrainCurrentDestructorPass() {
    std::vector<BionicTlsDestructorCall> calls(armr_tls_pass(get(), host_.get(), nullptr, 0));
    if (!calls.empty()) calls.resize(armr_tls_pass(get(), host_.get(), calls.data(), calls.size()));
    return calls;
}
std::size_t BionicTls::DiscardCurrentThreadDestructors() { return Call(ARMR_TLS_DISCARD); }
bool BionicTls::CompleteCurrentDestructorCall() { return Call(ARMR_TLS_COMPLETE) != 0; }
bool BionicTls::ClearCurrentThreadValues(std::string* error) {
    if (Call(ARMR_TLS_CLEAR)) return true;
    if (error) *error = "current thread is not attached to bionic state";
    return false;
}
std::size_t BionicTls::current_thread_destructor_count() const { return Call(ARMR_TLS_DESTRUCTORS); }
std::size_t BionicTls::key_count() const { return Call(ARMR_TLS_KEYS); }
std::size_t BionicTls::thread_value_count() const { return Call(ARMR_TLS_VALUES); }

}  // namespace isomr
