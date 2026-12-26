#include "rust_modules.h"

#include "bionic_files.h"
#include "bionic_thread_state.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "guest_jni.h"
#include "import_registry.h"

#include <array>
#include <cstddef>
#include <cstdio>
#include <optional>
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

}  // namespace

struct RustHost::Access {
    static RustHost& Self(void* context) {
        return *static_cast<RustHost*>(context);
    }
    static int ValidAssetManager(void* context, std::uint64_t env,
                                 std::uint64_t object) {
        GuestJni* const jni = Self(context).jni_;
        return jni != nullptr && jni->IsCurrentEnvironmentReference(env) &&
               jni->IsObjectReferenceOfType(object, "Landroid/content/res/AssetManager;");
    }
    static int Read(void* context, std::uint64_t address, std::uint8_t* to,
                    std::size_t size) {
        return Self(context).memory_->Read(address, to, size) ? 1 : 0;
    }
    static int Write(void* context, std::uint64_t address,
                     const std::uint8_t* from, std::size_t size) {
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
    static int FileOpen(void* context, std::uint64_t path,
                        std::uint64_t flags, std::uint64_t mode) {
        BionicFileSystem* const files = Self(context).files_;
        return files != nullptr ? files->Open(path, flags, mode) : -1;
    }
    static int FileClose(void* context, int descriptor) {
        BionicFileSystem* const files = Self(context).files_;
        return files != nullptr ? files->Close(descriptor) : -1;
    }
    static std::int64_t FileRead(void* context, int descriptor,
                                 std::uint64_t to, std::uint64_t size) {
        BionicFileSystem* const files = Self(context).files_;
        return files != nullptr ? files->Read(descriptor, to, size) : -1;
    }
    static std::int64_t FileWrite(void* context, int descriptor,
                                  std::uint64_t from, std::uint64_t size) {
        BionicFileSystem* const files = Self(context).files_;
        return files != nullptr ? files->Write(descriptor, from, size) : -1;
    }
    static std::int64_t FileSeek(void* context, int descriptor,
                                 std::int64_t offset, int origin) {
        BionicFileSystem* const files = Self(context).files_;
        return files != nullptr ? files->Lseek64(descriptor, offset, origin)
                                : -1;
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
    static const BionicFileSystem::FileReference& File(std::uint64_t handle) {
        return *reinterpret_cast<const BionicFileSystem::FileReference*>(
            handle);
    }
    static std::uint64_t FileRetain(void* context, int descriptor) {
        BionicFileSystem* const files = Self(context).files_;
        if (files == nullptr) return 0;
        BionicFileSystem::FileReference file = files->RetainFile(descriptor);
        if (!file) return 0;
        return reinterpret_cast<std::uint64_t>(
            new BionicFileSystem::FileReference(std::move(file)));
    }
    static void FileDrop(void*, std::uint64_t handle) { delete &File(handle); }
    static int FileWritable(void* context, std::uint64_t handle) {
        return Self(context).files_->IsWritable(File(handle)) ? 1 : 0;
    }
    static std::int64_t FilePread(void* context, std::uint64_t handle,
                                  std::uint64_t to, std::uint64_t size,
                                  std::uint64_t offset) {
        return Self(context).files_->Pread64(
            File(handle), to, size, static_cast<std::int64_t>(offset));
    }
    static std::int64_t FilePwrite(void* context, std::uint64_t handle,
                                   std::uint64_t from, std::uint64_t size,
                                   std::uint64_t offset) {
        return Self(context).files_->Pwrite64(
            File(handle), from, size, static_cast<std::int64_t>(offset));
    }
    static int ReleaseFileLocks(void* context, const std::uint64_t* handles,
                                std::size_t count) {
        BionicFileSystem* const files = Self(context).files_;
        if (files == nullptr) return 1;
        std::vector<BionicFileSystem::FileReference> retained;
        for (std::size_t index = 0; index < count; ++index)
            retained.push_back(File(handles[index]));
        BionicFileSystem::ProcessExitLockCleanup cleanup;
        std::string ignored;
        if (!files->ReleaseLocksForProcessExit(retained, &cleanup, &ignored))
            return 0;
        if (cleanup.locks != 0)
            std::fprintf(stderr,
                         "ISOMR_BIONIC_PROCESS_EXIT_FILE_LOCKS records=%zu "
                         "released=%zu\n",
                         cleanup.records, cleanup.locks);
        return 1;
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
                   BionicThreadState* threads, BionicFileSystem* files)
    : heap_(heap), memory_(memory), threads_(threads), files_(files) {
    host_.context = this;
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
    host_.file_open = Access::FileOpen;
    host_.file_close = Access::FileClose;
    host_.file_read = Access::FileRead;
    host_.file_write = Access::FileWrite;
    host_.file_seek = Access::FileSeek;
    host_.map_reserve = Access::MapReserve;
    host_.map_release = Access::MapRelease;
    host_.map_protect = Access::MapProtect;
    host_.map_discard = Access::MapDiscard;
    host_.file_retain = Access::FileRetain;
    host_.file_drop = Access::FileDrop;
    host_.file_writable = Access::FileWritable;
    host_.file_pread = Access::FilePread;
    host_.file_pwrite = Access::FilePwrite;
    host_.release_file_locks = Access::ReleaseFileLocks;
    host_.valid_asset_manager = Access::ValidAssetManager;
    host_.jni_notes = Access::JniNotes;
}

RustModules::RustModules(GuestHeap* heap, GuestAddressSpace* memory,
                         BionicThreadState* threads, BionicFileSystem* files)
    : host_(heap, memory, threads, files),
      runtime_(armr_rt_create(host_.get())) {}

bool RustModules::RegisterImports(Aarch64ImportRegistry* registry,
                                  std::string* error, GuestJni* jni) {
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
                [runtime, index](Registers* registers,
                                 std::string* dispatch_error) {
                    ErrorBuffer message;
                    return message.Finish(
                        armr_rt_call(runtime, index, Raw(registers),
                                     message.data(), message.size()),
                        dispatch_error);
                },
                error))
            return false;
    }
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
