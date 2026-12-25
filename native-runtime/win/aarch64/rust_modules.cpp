#include "rust_modules.h"

#include "bionic_format.h"
#include "bionic_thread_state.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "import_registry.h"

#include <array>
#include <cstddef>
#include <optional>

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

// Receives the message of a failed Rust call.
class ErrorBuffer {
public:
    char* data() { return text_.data(); }
    std::size_t size() const { return text_.size(); }
    // Passes on the outcome of the call and, when it failed, its message.
    bool Finish(int outcome, std::string* error) const {
        if (outcome == 0 && error != nullptr) *error = text_.data();
        return outcome != 0;
    }

private:
    std::array<char, 512> text_;
};

ArmrRtRegisters* Raw(Registers* registers) {
    return reinterpret_cast<ArmrRtRegisters*>(registers);
}
const ArmrRtRegisters* Raw(const Registers* registers) {
    return reinterpret_cast<const ArmrRtRegisters*>(registers);
}

void AppendText(void* context, const char* text, std::size_t size) {
    static_cast<std::string*>(context)->append(text, size);
}

}  // namespace

struct RustHost::Access {
    static RustHost& Self(void* context) {
        return *static_cast<RustHost*>(context);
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
    static void Describe(void* context, std::uint64_t address,
                         std::size_t size, ArmrRtText text,
                         void* text_context) {
        const std::string range =
            Self(context).memory_->DescribeRange(address, size);
        text(text_context, range.data(), range.size());
    }
};

RustHost::RustHost(GuestHeap* heap, GuestAddressSpace* memory,
                   BionicThreadState* threads)
    : heap_(heap), memory_(memory), threads_(threads) {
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
}

RustModules::RustModules(GuestHeap* heap, GuestAddressSpace* memory,
                         BionicThreadState* threads)
    : host_(heap, memory, threads), runtime_(armr_rt_create(host_.get())) {}

bool RustModules::RegisterImports(Aarch64ImportRegistry* registry,
                                  std::string* error) {
    if (registry == nullptr) return false;
    if (armr_rt_version() != ARMR_RT_VERSION) {
        if (error != nullptr)
            *error = "the Rust runtime modules are from another version";
        return false;
    }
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
    return true;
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

// bionic_format.h: formatting for the log and stdio modules.

bool FormatBionicVariadicCall(GuestHeap* heap, GuestAddressSpace* memory,
                              const Registers& registers,
                              std::size_t named_general_arguments,
                              std::uint64_t format_address,
                              std::string* output, std::string* error) {
    if (memory == nullptr || output == nullptr) return false;
    output->clear();
    const RustHost host(heap, memory, nullptr);
    ErrorBuffer message;
    return message.Finish(
        armr_rt_format(host.get(), Raw(&registers), named_general_arguments,
                       0, format_address, AppendText, output, message.data(),
                       message.size()),
        error);
}

bool FormatBionicVaList(GuestAddressSpace* memory,
                        std::uint64_t format_address,
                        std::uint64_t list_address, std::string* output,
                        std::string* error) {
    if (memory == nullptr || output == nullptr || list_address == 0) {
        if (error != nullptr)
            *error = "va_list formatting configuration is invalid";
        return false;
    }
    output->clear();
    const RustHost host(nullptr, memory, nullptr);
    const Registers unused{};
    ErrorBuffer message;
    return message.Finish(
        armr_rt_format(host.get(), Raw(&unused), 0, list_address,
                       format_address, AppendText, output, message.data(),
                       message.size()),
        error);
}

bool ScanBionicBuffer(GuestAddressSpace* memory, const std::string& input,
                      const std::string& format, const Registers& registers,
                      std::size_t* consumed, std::uint64_t* raw_result,
                      std::string* error) {
    if (memory == nullptr || raw_result == nullptr) return false;
    const RustHost host(nullptr, memory, nullptr);
    ErrorBuffer message;
    return message.Finish(
        armr_rt_scan(host.get(), Raw(&registers), input.data(), input.size(),
                     format.data(), format.size(), consumed, raw_result,
                     message.data(), message.size()),
        error);
}

}  // namespace isomr
