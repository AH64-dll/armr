#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include "host_platform.h"

#include "aarch64_guest_session.h"
#include "armr_cpu.h"
#include "../../../native/shared/guest_counter.hpp"

#include "elf64_modules.h"
#include "guest_heap.h"
#include "guest_thread_stack.h"
#include "import_registry.h"
#include "native_import_probe.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <limits>
#include <mutex>
#include <optional>
#include <sstream>
#include <thread>
#include <unordered_map>
#include <utility>
#include <vector>

#include "dynarmic/interface/A64/a64.h"
#include "dynarmic/interface/A64/config.h"
#include "dynarmic/interface/exclusive_monitor.h"

namespace isomr {

static_assert(sizeof(ArmrHeapCache) == 40);
static_assert(sizeof(ArmrHeapCachePair) == 80);
static_assert(alignof(ArmrHeapCachePair) == 8);
static_assert(sizeof(ArmrHeapCachePairStats) == 56);

// Global guest-instruction counter incremented by every session's AddTicks.
// Used for coarse instruction-throughput diagnostics.
std::atomic<std::uint64_t> g_armr_instructions_executed{0};

struct Aarch64SvcImportTelemetryAccumulator::Storage {
    std::vector<Aarch64SvcImportTelemetry> entries;
    std::size_t active_count = 0;
};

bool Aarch64SvcImportTelemetryAccumulator::Prepare(
    std::span<const std::string_view> import_names) noexcept {
    try {
        auto storage = std::make_shared<Storage>();
        storage->entries.resize(import_names.size());
        for (std::size_t index = 0; index < import_names.size(); ++index)
            storage->entries[index].name = std::string(import_names[index]);
        storage_ = std::move(storage);
        return true;
    } catch (...) {
        storage_.reset();
        return false;
    }
}

void Aarch64SvcImportTelemetryAccumulator::Accumulate(
    std::uint32_t immediate, std::uint64_t wall_time_ns) noexcept {
    if (!storage_ || immediate == 0 || immediate > storage_->entries.size())
        return;
    Aarch64SvcImportTelemetry& entry = storage_->entries[immediate - 1];
    if (entry.invocations == 0) ++storage_->active_count;
    armr_cpu_elapsed(&entry, wall_time_ns);
}

void Aarch64SvcImportTelemetryAccumulator::
    AccumulateSuccessfulNanosleepRequest(
        std::uint32_t immediate, std::uint64_t requested_ns) noexcept {
    AccumulateSuccessfulNanosleepRequests(
        immediate, 1, requested_ns, requested_ns);
}

void Aarch64SvcImportTelemetryAccumulator::
    AccumulateSuccessfulNanosleepRequests(
        std::uint32_t immediate, std::uint64_t request_count,
        std::uint64_t requested_total_ns,
        std::uint64_t requested_max_ns) noexcept {
    if (!storage_ || immediate == 0 || immediate > storage_->entries.size())
        return;
    Aarch64SvcImportTelemetry& entry = storage_->entries[immediate - 1];
    armr_cpu_sleep(&entry, request_count, requested_total_ns, requested_max_ns);
}

std::size_t Aarch64SvcImportTelemetryAccumulator::size() const noexcept {
    return storage_ ? storage_->active_count : 0;
}

const Aarch64SvcImportTelemetry&
Aarch64SvcImportTelemetryAccumulator::operator[](
    std::size_t active_index) const noexcept {
    static const Aarch64SvcImportTelemetry empty;
    if (!storage_) return empty;
    for (const Aarch64SvcImportTelemetry& entry : storage_->entries) {
        if (entry.invocations != 0 && active_index-- == 0) return entry;
    }
    return empty;
}

std::span<const Aarch64SvcImportTelemetry>
Aarch64SvcImportTelemetryAccumulator::entries() const noexcept {
    return storage_ ? std::span<const Aarch64SvcImportTelemetry>(
                          storage_->entries)
                    : std::span<const Aarch64SvcImportTelemetry>();
}

void AccumulateAarch64SvcImportTelemetry(
    Aarch64GuestCallTelemetry* telemetry, std::uint32_t immediate,
    std::uint64_t wall_time_ns) noexcept {
    if (telemetry == nullptr) return;
    telemetry->svc_imports.Accumulate(immediate, wall_time_ns);
}

void AccumulateAarch64GuestPcTelemetry(
    Aarch64GuestCallTelemetry* telemetry,
    std::uint64_t program_counter,
    std::uint64_t link_register,
    std::uint64_t parent_link_register,
    std::uint64_t register_0,
    std::uint64_t register_1,
    std::uint64_t register_2,
    std::uint64_t register_3,
    std::uint64_t register_8,
    std::uint64_t register_10,
    std::uint64_t register_11,
    std::uint64_t register_19,
    std::uint64_t register_22,
    std::uint64_t register_24) noexcept {
    if (telemetry == nullptr || program_counter == 0 ||
        !telemetry->guest_pc_histogram)
        return;
    ++telemetry->guest_pc_samples;
    static_assert(sizeof(Aarch64GuestPcTelemetry) == 25 * sizeof(std::uint64_t));
    static_assert(offsetof(Aarch64GuestPcTelemetry, samples) ==
                  23 * sizeof(std::uint64_t));
    const std::array<std::uint64_t, 3> key{
        program_counter, link_register, parent_link_register};
    const std::array<std::uint64_t, 10> values{
        register_0, register_1, register_2, register_3, register_8,
        register_10, register_11, register_19, register_22, register_24};
    auto& histogram = *telemetry->guest_pc_histogram;
    armr_cpu_sample(histogram.data(), histogram.size(), key.data(), values.data());
}

namespace {

namespace A64 = Dynarmic::A64;

constexpr std::uint64_t kTerminalAddress = 0x7ffffffff000ULL;
constexpr std::uint32_t kTerminalBreak = 0xd4200000U;
static_assert(sizeof(Aarch64CallArgument) == sizeof(ArmrArgument));
static_assert(alignof(Aarch64CallArgument) == alignof(ArmrArgument));
static_assert(offsetof(Aarch64CallArgument, bits) == offsetof(ArmrArgument, bits));
static_assert(static_cast<unsigned>(Aarch64CallArgumentKind::kVector128) == 3);
static_assert(static_cast<unsigned>(Aarch64SvcCategory::kOther) == 7);

Aarch64SvcCategory ClassifySvcCategory(
    std::optional<std::string_view> import_name,
    std::uint64_t x0, std::uint64_t x2) {
    if (!import_name) return Aarch64SvcCategory::kOther;
    return static_cast<Aarch64SvcCategory>(
        armr_cpu_category(import_name->data(), import_name->size(), x0, x2));
}

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

std::string HexAddress(std::uint64_t address) {
    std::ostringstream text;
    text << "0x" << std::hex << address;
    return text.str();
}

const char* ExceptionName(A64::Exception exception) {
    switch (exception) {
        case A64::Exception::UnallocatedEncoding:
            return "unallocated-encoding";
        case A64::Exception::ReservedValue:
            return "reserved-value";
        case A64::Exception::UnpredictableInstruction:
            return "unpredictable-instruction";
        case A64::Exception::WaitForInterrupt:
            return "wait-for-interrupt";
        case A64::Exception::WaitForEvent:
            return "wait-for-event";
        case A64::Exception::SendEvent:
            return "send-event";
        case A64::Exception::SendEventLocal:
            return "send-event-local";
        case A64::Exception::Yield:
            return "yield";
        case A64::Exception::Breakpoint:
            return "breakpoint";
        case A64::Exception::NoExecuteFault:
            return "no-execute-fault";
    }
    return "unknown";
}

bool ReadCurrentThreadCpuTime(std::uint64_t* result) {
    if (result == nullptr) return false;
    std::uint64_t kernel_ticks = 0;
    std::uint64_t user_ticks = 0;
    if (!host::CurrentThreadCpuTime100ns(&kernel_ticks, &user_ticks))
        return false;
    if (kernel_ticks > UINT64_MAX - user_ticks) return false;
    *result = kernel_ticks + user_ticks;
    return true;
}

}  // namespace

class Aarch64ExclusiveMonitor::Impl {
public:
    explicit Impl(std::size_t processor_capacity)
        : monitor(processor_capacity),
          slots(armr_processors_create(processor_capacity), armr_processors_destroy) {
        if (!slots) throw std::bad_alloc();
    }

    std::optional<std::size_t> Acquire() {
        const auto id = armr_processors_acquire(slots.get());
        if (id == SIZE_MAX) return std::nullopt;
        return id;
    }

    void Release(std::size_t processor) {
        armr_processors_release(slots.get(), processor, &monitor,
            [](void* raw, std::size_t id) noexcept {
                static_cast<Dynarmic::ExclusiveMonitor*>(raw)->ClearProcessor(id);
            });
    }

    Dynarmic::ExclusiveMonitor monitor;
    std::unique_ptr<ArmrProcessors, decltype(&armr_processors_destroy)> slots;
};

Aarch64ExclusiveMonitor::Aarch64ExclusiveMonitor(
    std::size_t processor_capacity)
    : impl_(processor_capacity == 0
                ? nullptr
                : std::make_unique<Impl>(processor_capacity)) {}
Aarch64ExclusiveMonitor::~Aarch64ExclusiveMonitor() = default;

Aarch64CallArgument Aarch64CallArgument::General64(std::uint64_t value) {
    return {Aarch64CallArgumentKind::kGeneral64, {value, 0}};
}

Aarch64CallArgument Aarch64CallArgument::Float32Bits(std::uint32_t value) {
    return {Aarch64CallArgumentKind::kFloat32, {value, 0}};
}

Aarch64CallArgument Aarch64CallArgument::Float64Bits(std::uint64_t value) {
    return {Aarch64CallArgumentKind::kFloat64, {value, 0}};
}

Aarch64CallArgument Aarch64CallArgument::Vector128Bits(
    std::array<std::uint64_t, 2> value) {
    return {Aarch64CallArgumentKind::kVector128, value};
}

class Aarch64GuestSession::Impl final : public A64::UserCallbacks {
public:
    class CallTelemetryScope {
    public:
        explicit CallTelemetryScope(Impl* owner)
            : owner_(owner), active_(owner_->BeginCallTelemetry()) {}
        ~CallTelemetryScope() {
            if (active_) owner_->FinishCallTelemetry(succeeded_);
        }
        void MarkSucceeded() { succeeded_ = true; }

    private:
        Impl* owner_ = nullptr;
        bool active_ = false;
        bool succeeded_ = false;
    };

    Impl(Aarch64ExclusiveMonitor* exclusive_monitor,
         Elf64ModuleSet* modules, const Aarch64ImportRegistry* imports,
         GuestHeap* heap, std::uint64_t stack, std::size_t stack_size,
         std::uint64_t thread_pointer, std::uint64_t instruction_budget,
         Aarch64MemoryCaptureConfig memory_capture,
         std::shared_ptr<WorkerExecutionTelemetry> execution_telemetry,
         Aarch64GuestProcessExitCancellation process_exit_cancellation)
        : exclusive_monitor_(exclusive_monitor), modules_(modules),
          imports_(imports), heap_(heap), stack_(stack),
          stack_size_(stack_size), thread_pointer_(thread_pointer),
          instruction_budget_(instruction_budget),
          memory_capture_config_(memory_capture),
          execution_telemetry_(std::move(execution_telemetry)),
          process_exit_cancellation_(
              std::move(process_exit_cancellation)) {}

    ~Impl() override {
        if (execution_telemetry_)
            execution_telemetry_->Publish(WorkerExecutionPhase::kDestroyed,
                                          false, 0);
        jit_.reset();
        if (exclusive_monitor_ != nullptr && processor_id_)
            exclusive_monitor_->impl_->Release(*processor_id_);
        if (heap_ != nullptr && stack_ != 0) {
            std::string ignored;
            (void)heap_->Release(stack_, &ignored);
        }
        if (report_heap_cache_stats_) {
            ReportHeapCacheStats("read", read_pair_stats_);
            ReportHeapCacheStats("write", write_pair_stats_);
        }
    }

    bool Initialize(std::string* error) {
        const bool memory_capture_valid =
            (memory_capture_config_.access ==
                 Aarch64MemoryCaptureAccess::kNone) ==
                (memory_capture_config_.watch_generation == 0) &&
            memory_capture_config_.occurrence != 0;
        const bool process_exit_cancellation_valid =
            static_cast<bool>(process_exit_cancellation_.requested) ==
            static_cast<bool>(process_exit_cancellation_.observed);
        if (modules_ == nullptr || imports_ == nullptr || heap_ == nullptr ||
            stack_ == 0 || stack_size_ < 4096 ||
            stack_size_ % 16 != 0 || instruction_budget_ == 0 ||
            stack_ > std::numeric_limits<std::uint64_t>::max() - stack_size_ ||
            (stack_ + stack_size_) % 16 != 0 ||
            heap_->ContainsAddress(kTerminalAddress) ||
            modules_->ReadCode(kTerminalAddress, &terminal_probe_,
                               sizeof(terminal_probe_)) ||
            (kTerminalAddress >= imports_->guest_base() &&
             kTerminalAddress <
                 imports_->guest_base() + imports_->code_size()) ||
            !memory_capture_valid || !process_exit_cancellation_valid) {
            SetError(error, "AArch64 guest session configuration is invalid");
            return false;
        }
        if (exclusive_monitor_ != nullptr) {
            if (exclusive_monitor_->impl_ == nullptr) {
                SetError(error,
                         "AArch64 exclusive monitor configuration is invalid");
                return false;
            }
            processor_id_ = exclusive_monitor_->impl_->Acquire();
            if (!processor_id_) {
                SetError(error,
                         "AArch64 exclusive monitor has no free processor slot");
                return false;
            }
        } else {
            owned_monitor_ =
                std::make_unique<Dynarmic::ExclusiveMonitor>(1);
            processor_id_ = 0;
        }
        forensic_memory_callbacks_ =
            heap_->heap_watch_diagnostics_configured() ||
            memory_capture_config_.access !=
                Aarch64MemoryCaptureAccess::kNone ||
            memory_capture_config_.breakpoint_address != 0;
        static std::once_flag fast_marker;
        static std::once_flag forensic_marker;
        std::call_once(forensic_memory_callbacks_ ? forensic_marker
                                                  : fast_marker,
                       [this]() {
                           std::printf(
                               "ISOMR_AARCH64_MEMORY_CALLBACK mode=%s\n",
                               forensic_memory_callbacks_ ? "forensic"
                                                          : "fast");
                       });
        A64::UserConfig config;
        config.cntfrq_el0 = armr::guest_counter::hz;
        config.wall_clock_cntpct = true; // real monotonic nanoseconds, independent of the instruction budget
        config.callbacks = this;
        config.tpidr_el0 = &thread_pointer_;
        config.processor_id = *processor_id_;
        config.global_monitor =
            exclusive_monitor_ != nullptr
                ? &exclusive_monitor_->impl_->monitor
                : owned_monitor_.get();
        config.check_halt_on_memory_access =
            memory_capture_config_.access !=
                Aarch64MemoryCaptureAccess::kNone &&
            memory_capture_config_.watch_generation != 0;
        // Pick the smallest legal direct-table address space that covers the
        // whole heap arena [guest_base, guest_base + capacity). A high or
        // oversized arena cannot be covered and leaves the table disabled,
        // so all accesses keep the exact checked-callback behavior.
        static const bool no_direct_table = host::EnvSet("ARMR_NO_DIRECT_TABLE");
        const std::size_t table_bits = (!forensic_memory_callbacks_ && !no_direct_table)
            ? heap_->SelectJitPageTable() : 0;
        if (table_bits != 0) {
            config.page_table = heap_->direct_page_table_entries();
            config.page_table_address_space_bits = table_bits;
            config.silently_mirror_page_table = false;
        }
        try {
            jit_ = std::make_unique<A64::Jit>(config);
        } catch (...) {
            SetError(error, "AArch64 guest JIT creation failed");
            return false;
        }
        // Use the existing category-level measurement on *all* local guest
        // sessions, including actual native_app_glue render threads. Default
        // off. No registers, pointers, call stacks, or guest data are reported.
        report_import_cost_ = host::Env("ARMR_REPORT_IMPORT_COST") == "1";
        // Same-binary diagnostic opt-out keeps the original checked
        // two-call ABI path for an exact paired performance comparison.
        // Matched EI.57 runs found no checked-path speedup and two direct-path
        // regressions. Keep legacy as the production default; the fused ABI
        // remains opt-in for measured experiments and explicit CI parity.
        fused_memory_callbacks_ = host::Env("ARMR_ENABLE_FUSED_CALLBACK") == "1"
            && host::Env("ARMR_DISABLE_FUSED_CALLBACK") != "1";
        // Explicit separate per-session range-cache experiment only. Existing
        // mapped modules and fused/forensic routes keep their old behavior.
        if (!fused_memory_callbacks_ && !forensic_memory_callbacks_) {
            const auto ways = host::Env("ARMR_HEAP_CACHE_WAYS");
            heap_cache_ways_ = ways == "1" ? 1u : ways == "2" ? 2u : 0u;
            report_heap_cache_stats_ = heap_cache_ways_ != 0
                && host::Env("ARMR_REPORT_HEAP_CACHE_STATS") == "1";
        }
        // Expose the already-tested full-call memory counters and 1/1024
        // callback sample timing on real worker sessions for the separate
        // diagnostic run. No new hot-path overhead when neither flag is set.
        // Use only one diagnostic mode per run; full mode takes precedence.
        if (host::Env("ARMR_REPORT_MEMORY_CALLBACK_COST") == "1")
            telemetry_mode_=Aarch64CallTelemetryMode::kFull;
        else if (report_import_cost_)
            telemetry_mode_=Aarch64CallTelemetryMode::kSvcCategory;
        // An opt-in setup receipt; there is no branch/counter on memory accesses.
        // "direct-eligible" does not imply that every guest load hit a mapped page.
        static const bool report = host::EnvSet("ARMR_REPORT_MEMORY_PATH");
        if (report) {
            const char* path = forensic_memory_callbacks_ ? "checked-observed"
                : (no_direct_table ? "checked-requested" : (table_bits != 0
                    ? "direct-eligible" : "checked-unavailable"));
            std::printf("ARMR_MEMORY_PATH mode=%s table_bits=%zu\n", path, table_bits);
            std::printf("ARMR_MEMORY_CALLBACK path=%s\n",fused_memory_callbacks_?"fused":"legacy");
            std::printf("ARMR_HEAP_CACHE_PATH ways=%u\n", static_cast<unsigned>(heap_cache_ways_));
        }
        return true;
    }

    bool Call(std::uint64_t function,
              const std::array<std::uint64_t, 8>& arguments,
              std::uint64_t* result, std::string* error) {
        if (result == nullptr) {
            SetError(error, "guest result is null");
            return false;
        }
        std::vector<Aarch64CallArgument> entry_arguments;
        entry_arguments.reserve(arguments.size());
        for (const std::uint64_t argument : arguments)
            entry_arguments.push_back(Aarch64CallArgument::General64(argument));
        Aarch64CallResult entry_result{};
        if (!CallEntry(function, entry_arguments, &entry_result, error))
            return false;
        *result = entry_result.x0;
        return true;
    }

    bool SetInstructionBudgetForNextCall(
        std::uint64_t instruction_budget, std::string* error) {
        if (instruction_budget == 0) {
            SetError(error, "guest instruction budget is zero");
            return false;
        }
        const std::lock_guard lock(call_mutex_);
        instruction_budget_ = instruction_budget;
        return true;
    }

    bool SetOwnerThreadInterSliceCallback(
        std::uint64_t slice_instruction_budget,
        Aarch64OwnerThreadInterSliceCallback callback,
        std::string* error,
        bool renew_total_budget_after_slice) {
        if (slice_instruction_budget == 0 || !callback) {
            SetError(error,
                     "guest inter-slice callback configuration is invalid");
            return false;
        }
        const std::lock_guard lock(call_mutex_);
        inter_slice_instruction_budget_ = slice_instruction_budget;
        inter_slice_callback_ = std::move(callback);
        inter_slice_owner_thread_ = std::this_thread::get_id();
        inter_slice_renews_total_budget_ = renew_total_budget_after_slice;
        return true;
    }

    bool SetOwnerThreadExecutionBreakpoint(
        std::uint64_t guest_address,
        Aarch64OwnerThreadExecutionBreakpointCallback callback,
        std::string* error) {
        if (guest_address == 0 || (guest_address & 3U) != 0 || !callback) {
            SetError(error,
                     "guest execution breakpoint configuration is invalid");
            return false;
        }
        const std::lock_guard lock(call_mutex_);
        std::uint32_t instruction = 0;
        if (jit_ == nullptr ||
            !ReadExecutableInstruction(guest_address, &instruction)) {
            SetError(error,
                     "guest execution breakpoint is not executable");
            return false;
        }
        for (const ExecutionBreakpoint& breakpoint : execution_breakpoints_)
            jit_->InvalidateCacheRange(breakpoint.address,
                                       sizeof(instruction));
        execution_breakpoints_.clear();
        execution_breakpoints_.push_back(
            ExecutionBreakpoint{guest_address, std::move(callback)});
        execution_breakpoint_owner_thread_ = std::this_thread::get_id();
        pending_execution_breakpoint_address_ = 0;
        jit_->InvalidateCacheRange(guest_address, sizeof(instruction));
        return true;
    }

    void ClearOwnerThreadExecutionBreakpoint() {
        const std::lock_guard lock(call_mutex_);
        if (jit_ != nullptr) {
            for (const ExecutionBreakpoint& breakpoint :
                 execution_breakpoints_) {
                jit_->InvalidateCacheRange(breakpoint.address,
                                           sizeof(std::uint32_t));
            }
        }
        execution_breakpoints_.clear();
        execution_breakpoint_owner_thread_ = {};
        pending_execution_breakpoint_address_ = 0;
    }

    bool AddOwnerThreadExecutionBreakpoint(
        std::uint64_t guest_address,
        Aarch64OwnerThreadExecutionBreakpointCallback callback,
        std::string* error) {
        if (guest_address == 0 || (guest_address & 3U) != 0 || !callback) {
            SetError(error,
                     "guest execution breakpoint configuration is invalid");
            return false;
        }
        const std::lock_guard lock(call_mutex_);
        std::uint32_t instruction = 0;
        if (jit_ == nullptr ||
            !ReadExecutableInstruction(guest_address, &instruction)) {
            SetError(error,
                     "guest execution breakpoint is not executable");
            return false;
        }
        const auto duplicate = std::find_if(
            execution_breakpoints_.begin(), execution_breakpoints_.end(),
            [guest_address](const ExecutionBreakpoint& breakpoint) {
                return breakpoint.address == guest_address;
            });
        if (duplicate != execution_breakpoints_.end()) {
            SetError(error, "guest execution breakpoint already exists");
            return false;
        }
        const std::thread::id owner = std::this_thread::get_id();
        if (!execution_breakpoints_.empty() &&
            execution_breakpoint_owner_thread_ != owner) {
            SetError(error,
                     "guest execution breakpoints belong to a different thread");
            return false;
        }
        execution_breakpoints_.push_back(
            ExecutionBreakpoint{guest_address, std::move(callback)});
        execution_breakpoint_owner_thread_ = owner;
        pending_execution_breakpoint_address_ = 0;
        jit_->InvalidateCacheRange(guest_address, sizeof(instruction));
        return true;
    }

    void RemoveOwnerThreadExecutionBreakpoint(std::uint64_t guest_address) {
        const std::lock_guard lock(call_mutex_);
        const auto breakpoint = std::find_if(
            execution_breakpoints_.begin(), execution_breakpoints_.end(),
            [guest_address](const ExecutionBreakpoint& candidate) {
                return candidate.address == guest_address;
            });
        if (breakpoint == execution_breakpoints_.end()) return;
        if (jit_ != nullptr)
            jit_->InvalidateCacheRange(breakpoint->address,
                                       sizeof(std::uint32_t));
        execution_breakpoints_.erase(breakpoint);
        if (pending_execution_breakpoint_address_ == guest_address)
            pending_execution_breakpoint_address_ = 0;
        if (execution_breakpoints_.empty())
            execution_breakpoint_owner_thread_ = {};
    }

    bool SetOwnerThreadInterSliceBudgetForNextSlice(
        std::uint64_t slice_instruction_budget, std::string* error) {
        if (!inter_slice_callback_active_ ||
            std::this_thread::get_id() != inter_slice_owner_thread_) {
            SetError(error,
                     "next inter-slice budget requires an active owner-thread "
                     "inter-slice callback");
            return false;
        }
        if (slice_instruction_budget == 0) {
            SetError(error, "next inter-slice budget is zero");
            return false;
        }
        next_inter_slice_instruction_budget_ = slice_instruction_budget;
        return true;
    }

    void ClearOwnerThreadInterSliceCallback() {
        const std::lock_guard lock(call_mutex_);
        inter_slice_callback_ = {};
        inter_slice_instruction_budget_ = 0;
        next_inter_slice_instruction_budget_ = 0;
        inter_slice_owner_thread_ = {};
        inter_slice_renews_total_budget_ = false;
    }

    bool CaptureGuestPcTelemetrySample(
        Aarch64GuestCallTelemetry* telemetry, std::string* error) const {
        if (!inter_slice_callback_active_ ||
            std::this_thread::get_id() != inter_slice_owner_thread_ ||
            jit_ == nullptr || telemetry == nullptr ||
            !telemetry->enabled ||
            telemetry->mode != Aarch64CallTelemetryMode::kFull ||
            !telemetry->guest_pc_histogram) {
            SetError(error,
                     "guest PC sample requires an active owner-thread "
                     "inter-slice callback and a full telemetry sink");
            return false;
        }
        std::uint64_t parent_link_register = 0;
        const std::uint64_t frame_pointer = jit_->GetRegister(29);
        if ((frame_pointer & 15U) == 0 && frame_pointer >= stack_ &&
            frame_pointer <= stack_ + stack_size_ - 16) {
            (void)heap_->Read(frame_pointer + sizeof(std::uint64_t),
                              &parent_link_register,
                              sizeof(parent_link_register));
        }
        AccumulateAarch64GuestPcTelemetry(
            telemetry, jit_->GetPC(), jit_->GetRegister(30),
            parent_link_register, jit_->GetRegister(0),
            jit_->GetRegister(1), jit_->GetRegister(2),
            jit_->GetRegister(3), jit_->GetRegister(8),
            jit_->GetRegister(10), jit_->GetRegister(11),
            jit_->GetRegister(19), jit_->GetRegister(22),
            jit_->GetRegister(24));
        return true;
    }

    void SetCallTelemetryEnabled(bool enabled) {
        SetCallTelemetryMode(enabled ? Aarch64CallTelemetryMode::kFull
                                     : Aarch64CallTelemetryMode::kOff);
    }

    void SetCallTelemetryMode(Aarch64CallTelemetryMode mode) {
        const std::lock_guard lock(call_mutex_);
        if (mode != Aarch64CallTelemetryMode::kOff &&
            mode != Aarch64CallTelemetryMode::kEnvelope &&
            mode != Aarch64CallTelemetryMode::kFull &&
            mode != Aarch64CallTelemetryMode::kSvcCategory)
            mode = Aarch64CallTelemetryMode::kOff;
        telemetry_mode_ = mode;
        if (mode == Aarch64CallTelemetryMode::kOff)
            last_call_telemetry_ = {};
    }

    Aarch64GuestCallTelemetry LastCallTelemetry() const {
        const std::lock_guard lock(call_mutex_);
        return last_call_telemetry_;
    }

    bool CallEntry(std::uint64_t function,
                   const std::vector<Aarch64CallArgument>& arguments,
                   Aarch64CallResult* result, std::string* error) {
        const std::lock_guard lock(call_mutex_);
        frame_returns_.clear(); // no pending callback can cross independent guest entries

        // Publish this thread's guest stack bounds so bionic's
        // pthread_getattr_np/pthread_attr_getstack report the real range for
        // the il2cpp Boehm GC's conservative stack scan.
        g_guest_thread_stack_base = stack_;
        g_guest_thread_stack_size = stack_size_;
        CallTelemetryScope telemetry_scope(this);
        struct ExecutionCallScope {
            std::shared_ptr<WorkerExecutionTelemetry> telemetry;
            A64::Jit* jit = nullptr;
            bool pc_valid = false;
            bool succeeded = false;
            ~ExecutionCallScope() {
                if (telemetry && !succeeded)
                    telemetry->Publish(WorkerExecutionPhase::kCallFailure,
                                       pc_valid, pc_valid ? jit->GetPC() : 0);
            }
        } execution_scope{execution_telemetry_, jit_.get()};
        std::uint32_t instruction = 0;
        if (inter_slice_callback_ &&
            inter_slice_owner_thread_ != std::this_thread::get_id()) {
            SetError(error,
                     "guest inter-slice callback belongs to a different thread");
            return false;
        }
        if (!execution_breakpoints_.empty() &&
            execution_breakpoint_owner_thread_ !=
                std::this_thread::get_id()) {
            SetError(
                error,
                "guest execution breakpoint belongs to a different thread");
            return false;
        }
        if (result == nullptr || jit_ == nullptr ||
            !modules_->ReadCode(function, &instruction, sizeof(instruction))) {
            SetError(error, "guest function is null or not executable");
            return false;
        }

        ArmrFrame frame{};
        std::array<char, 128> staging_error{};
        if (!armr_cpu_stage(
                heap_->get(),
                reinterpret_cast<const ArmrArgument*>(arguments.data()),
                arguments.size(), stack_, stack_size_, &frame, staging_error.data(),
                staging_error.size())) {
            SetError(error, staging_error.data());
            return false;
        }
        const auto entry_stack = frame.sp;
        const auto stack_top = stack_ + stack_size_;

        valid_ = true;
        stopped_ = false;
        failure_.clear();
        read_trace_count_ = 0;
        read_trace_next_ = 0;
        write_trace_count_ = 0;
        write_trace_next_ = 0;
        memory_access_capture_ = {};
        memory_capture_pending_ = false;
        pending_execution_breakpoint_address_ = 0;
        process_exit_cancellation_observed_ = false;
        next_inter_slice_instruction_budget_ = 0;
        for (std::size_t index = 0; index < 30; ++index)
            jit_->SetRegister(index, index < 8 ? frame.x[index] : 0);
        for (std::size_t index = 0; index < 32; ++index)
            jit_->SetVector(index, index < 8
                ? A64::Vector{frame.v[index][0], frame.v[index][1]}
                : A64::Vector{});
        jit_->SetRegister(30, kTerminalAddress);
        jit_->SetSP(entry_stack);
        jit_->SetPC(function);
        execution_scope.pc_valid = true;
        if (execution_telemetry_)
            execution_telemetry_->Publish(WorkerExecutionPhase::kCallEntry,
                                          true, jit_->GetPC());
        Dynarmic::HaltReason halt{};
        static const bool trace_call = [] {
            return host::EnvSet("ISOMR_CTR_TRACE");
        }();
        if (trace_call)
            std::fprintf(stderr, "CE enter fn=0x%llx\n",
                         (unsigned long long)function);
        // Rust drives the run loop. These synchronous operations borrow the
        // live JIT, its register bank and the owner-thread callbacks.
        auto step = [&](std::uint32_t action, std::uint64_t* next) -> int {
            if (action == ARMR_RUN) {
                if (ObserveProcessExitCancellation()) return ARMR_STOP;
                if (call_telemetry_active_)
                    ++last_call_telemetry_.jit_run_invocations;
                if (execution_telemetry_)
                    execution_telemetry_->Publish(
                        WorkerExecutionPhase::kBeforeRun, true, jit_->GetPC());
                if (trace_call)
                    std::fprintf(stderr, "CE pre-run fn=0x%llx pc=0x%llx\n",
                                 (unsigned long long)function,
                                 (unsigned long long)jit_->GetPC());
                halt = jit_->Run();
                if (trace_call)
                    std::fprintf(stderr,
                                 "CE post-run fn=0x%llx pc=0x%llx halt=%d\n",
                                 (unsigned long long)function,
                                 (unsigned long long)jit_->GetPC(), (int)halt);
                if (execution_telemetry_)
                    execution_telemetry_->Publish(
                        WorkerExecutionPhase::kAfterRun, true, jit_->GetPC());
                if (call_telemetry_active_)
                    last_call_telemetry_.halt_reason =
                        static_cast<std::uint64_t>(halt);
                if (pending_execution_breakpoint_address_ != 0)
                    return ARMR_BREAKPOINT;
                if (inter_slice_callback_ && valid_ && !stopped_ &&
                    !memory_capture_pending_)
                    return ARMR_YIELD;
                return ARMR_STOP;
            }
            if (action == ARMR_RESUME) {
                const std::uint64_t breakpoint_address =
                    pending_execution_breakpoint_address_;
                pending_execution_breakpoint_address_ = 0;
                const auto breakpoint = std::find_if(
                    execution_breakpoints_.begin(),
                    execution_breakpoints_.end(),
                    [breakpoint_address](const ExecutionBreakpoint& candidate) {
                        return candidate.address == breakpoint_address;
                    });
                if (breakpoint == execution_breakpoints_.end()) {
                    valid_ = false;
                    failure_ =
                        "guest execution breakpoint callback disappeared";
                    return 0;
                }
                Aarch64PausedExecutionState state;
                state.registers = jit_->GetRegisters();
                state.stack_pointer = jit_->GetSP();
                // Dynarmic advances its visible PC past the synthesized BRK
                // before raising the exception. Expose the exact skipped
                // guest instruction address promised by this API.
                state.program_counter = breakpoint_address;
                std::string callback_error;
                bool callback_succeeded = false;
                try {
                    callback_succeeded = breakpoint->callback(
                        &state, &callback_error);
                } catch (...) {
                    callback_error =
                        "guest execution breakpoint callback threw an exception";
                }
                std::uint32_t resumed_instruction = 0;
                const bool resumed_state_valid =
                    (state.program_counter & 3U) == 0 &&
                    (state.stack_pointer & 15U) == 0 &&
                    state.stack_pointer >= stack_ &&
                    state.stack_pointer <= stack_ + stack_size_ &&
                    (state.program_counter == kTerminalAddress ||
                     ReadExecutableInstruction(state.program_counter,
                                               &resumed_instruction));
                if (!callback_succeeded || !resumed_state_valid) {
                    valid_ = false;
                    if (!callback_succeeded) {
                        failure_ = callback_error.empty()
                                       ? "guest execution breakpoint callback failed"
                                       : "guest execution breakpoint callback failed: " +
                                             callback_error;
                    } else {
                        failure_ =
                            "guest execution breakpoint callback returned an invalid resume state";
                    }
                    return 0;
                }
                for (std::size_t index = 0; index < state.registers.size();
                     ++index)
                    jit_->SetRegister(index, state.registers[index]);
                jit_->SetSP(state.stack_pointer);
                jit_->SetPC(state.program_counter);
                return 1;
            }
            if (execution_telemetry_)
                execution_telemetry_->Publish(
                    WorkerExecutionPhase::kInterSlice, true, jit_->GetPC());
            if (full_call_telemetry_active_) {
                std::uint64_t parent_link_register = 0;
                const std::uint64_t frame_pointer = jit_->GetRegister(29);
                if ((frame_pointer & 15U) == 0 && frame_pointer >= stack_ &&
                    frame_pointer <= stack_ + stack_size_ - 16) {
                    (void)heap_->Read(frame_pointer + sizeof(std::uint64_t),
                                      &parent_link_register,
                                      sizeof(parent_link_register));
                }
                AccumulateAarch64GuestPcTelemetry(
                    &last_call_telemetry_, jit_->GetPC(),
                    jit_->GetRegister(30), parent_link_register,
                    jit_->GetRegister(0), jit_->GetRegister(1),
                    jit_->GetRegister(2), jit_->GetRegister(3),
                    jit_->GetRegister(8), jit_->GetRegister(10),
                    jit_->GetRegister(11),
                    jit_->GetRegister(19), jit_->GetRegister(22),
                    jit_->GetRegister(24));
            }
            std::string callback_error;
            bool callback_succeeded = false;
            std::optional<std::chrono::steady_clock::time_point>
                callback_start;
            if (call_telemetry_active_)
                callback_start = std::chrono::steady_clock::now();
            inter_slice_callback_active_ = true;
            try {
                callback_succeeded = inter_slice_callback_(&callback_error);
            } catch (...) {
                callback_error =
                    "guest inter-slice callback threw an exception";
            }
            inter_slice_callback_active_ = false;
            if (call_telemetry_active_ && callback_start) {
                ++last_call_telemetry_.inter_slice_callback_invocations;
                last_call_telemetry_.inter_slice_callback_wall_time_ns +=
                    static_cast<std::uint64_t>(
                        std::chrono::duration_cast<std::chrono::nanoseconds>(
                            std::chrono::steady_clock::now() -
                            *callback_start)
                            .count());
            }
            if (!callback_succeeded) {
                valid_ = false;
                failure_ = callback_error.empty()
                               ? "guest inter-slice callback failed"
                               : "guest inter-slice callback failed: " +
                                     callback_error;
                return 0;
            }
            *next = next_inter_slice_instruction_budget_;
            next_inter_slice_instruction_budget_ = 0;
            return 1;
        };
        bool threw = false;
        struct Context {
            decltype(step)* callback;
            bool* threw;
        } context{&step, &threw};
        const int ran = armr_cpu_drive(
            &budget_, instruction_budget_,
            inter_slice_callback_ ? inter_slice_instruction_budget_ : 0,
            inter_slice_renews_total_budget_, &context,
            [](void* p, std::uint32_t action, std::uint64_t* next) {
                auto& ctx = *static_cast<Context*>(p);
                try {
                    return (*ctx.callback)(action, next);
                } catch (...) {
                    *ctx.threw = true;
                    return 0;
                }
            });
        if (!ran || threw) {
            valid_ = false;
            failure_ = "guest execution driver failed";
        }
        bool call_succeeded = false;
        std::string call_error;
        Aarch64CallResult captured{};
        if (trace_call)
            std::fprintf(stderr,
                         "CE postloop fn=0x%llx pc=0x%llx valid=%d stopped=%d\n",
                         (unsigned long long)function,
                         (unsigned long long)jit_->GetPC(), (int)valid_,
                         (int)stopped_);
        if (process_exit_cancellation_observed_) {
            call_error = "guest call cancelled for process exit";
        } else if (memory_capture_pending_) {
            memory_access_capture_.program_counter = jit_->GetPC();
            memory_access_capture_.registers = jit_->GetRegisters();
            memory_access_capture_.stack_pointer = jit_->GetSP();
            std::ostringstream message;
            message << "guest memory capture access="
                    << (memory_access_capture_.access ==
                                Aarch64MemoryCaptureAccess::kRead
                            ? "read"
                            : "write")
                    << " generation="
                    << memory_access_capture_.watch_generation
                    << " occurrence=" << std::dec
                    << memory_access_capture_.occurrence
                    << " address=0x" << std::hex
                    << memory_access_capture_.address << " size=" << std::dec
                    << memory_access_capture_.size << " value=0x" << std::hex
                    << memory_access_capture_.value[0] << ":0x"
                    << memory_access_capture_.value[1] << " pc=0x"
                    << memory_access_capture_.program_counter;
            for (std::size_t index = 0;
                 index < memory_access_capture_.registers.size(); ++index)
                message << " x" << std::dec << index << "=0x" << std::hex
                        << memory_access_capture_.registers[index];
            message << " sp=0x" << memory_access_capture_.stack_pointer;
            const std::string recent_imports =
                imports_->RecentDispatchedNamesForCurrentThread(64);
            message << " recent-imports="
                    << (recent_imports.empty() ? "none" : recent_imports);
            const std::string recent_notes =
                imports_->RecentSemanticNotesForCurrentThread(64);
            message << " recent-notes="
                    << (recent_notes.empty() ? "none" : recent_notes);
            for (std::size_t index = 0;
                 index < memory_access_capture_.registers.size(); ++index) {
                const std::uint64_t address =
                    memory_access_capture_.registers[index];
                if (heap_->ContainsAddress(address)) {
                    message << " heap-x" << std::dec << index << '='
                            << heap_->DescribeRange(address, 1);
                    std::uint64_t first_word = 0;
                    if (heap_->Read(address, &first_word,
                                    sizeof(first_word)))
                        message << "-word0x" << std::hex << first_word;
                    if (index >= 19 && index <= 22) {
                        for (std::size_t word = 1; word < 10; ++word) {
                            std::uint64_t contents = 0;
                            if (!heap_->Read(address + word * sizeof(contents),
                                             &contents, sizeof(contents)))
                                break;
                            message << "-word" << std::dec << word << "x"
                                    << std::hex << contents;
                            if (heap_->ContainsAddress(contents)) {
                                std::uint64_t target_word = 0;
                                if (heap_->Read(contents, &target_word,
                                                sizeof(target_word)))
                                    message << "-word" << std::dec << word
                                            << "target"
                                            << heap_->DescribeRange(contents, 1)
                                            << "-targetword0x" << std::hex
                                            << target_word;
                            }
                        }
                    }
                }
            }
            call_error = message.str();
        } else if (!valid_ || !stopped_) {
            if (failure_.empty()) {
                std::uint32_t current_instruction = 0;
                std::string instruction_class = "unreadable";
                if (modules_->ReadCode(jit_->GetPC(), &current_instruction,
                                       sizeof(current_instruction)))
                    instruction_class = InstructionClass(current_instruction);
                std::ostringstream message;
                message << "guest call exhausted its instruction budget at pc=0x"
                        << std::hex << jit_->GetPC() << " class="
                        << instruction_class << " last-read="
                        << (last_read_heap_ ? "heap" : "module") << '-'
                        << (last_read_zero_ ? "zero" : "nonzero")
                        << " frame-chain=" << DescribeFrameChain();
                const std::string recent_imports =
                    imports_->RecentDispatchedNamesForCurrentThread(64);
                const std::string recent_jni =
                    imports_->RecentJniDispatchedNamesForCurrentThread(8);
                const std::string recent_notes =
                    imports_->RecentSemanticNotesForCurrentThread(64);
                message << " recent-imports="
                        << (recent_imports.empty() ? "none" : recent_imports)
                        << " recent-jni="
                        << (recent_jni.empty() ? "none" : recent_jni)
                        << " recent-notes="
                        << (recent_notes.empty() ? "none" : recent_notes);
                // Scan the live stack image for return addresses: the fp
                // chain is often broken on forced halts, but leaf/deep
                // frames still leave module-return pointers on the stack.
                {
                    std::ostringstream stack_scan;
                    int hits = 0;
                    int reads = 0;
                    const std::uint64_t sp = jit_->GetSP();
                    const std::uint64_t scan_end =
                        stack_ + stack_size_;
                    for (std::uint64_t addr = sp;
                         addr + sizeof(std::uint64_t) <= scan_end &&
                         hits < 24;
                         addr += sizeof(std::uint64_t)) {
                        std::uint64_t value = 0;
                        if (!heap_->Read(addr, &value, sizeof(value)))
                            break;
                        ++reads;
                        const auto resolved =
                            modules_->ResolveCodeAddress(value);
                        if (!resolved) continue;
                        stack_scan << (hits ? "," : "") << resolved->module
                                   << "+0x" << std::hex << resolved->offset
                                   << std::dec;
                        ++hits;
                    }
                    message << " stack-scan="
                            << (hits ? stack_scan.str()
                                     : std::string("none"))
                            << " scan-sp=0x" << std::hex << sp
                            << " stack-base=0x" << stack_
                            << " stack-size=0x" << stack_size_
                            << " reads=" << std::dec << reads;
                }
                call_error = message.str();
            } else {
                call_error = failure_;
            }
        } else if (jit_->GetSP() != entry_stack) {
            call_error = "guest call returned with an unbalanced stack";
        } else {
            captured.x0 = jit_->GetRegister(0);
            captured.v0 = jit_->GetVector(0);
            call_succeeded = true;
        }
        const bool cleanup_succeeded =
            armr_cpu_clear(heap_->get(), entry_stack, stack_top) != 0;
        jit_->SetSP(stack_top);
        if (!cleanup_succeeded) {
            SetError(error, call_error.empty()
                                ? "guest call stack cleanup failed"
                                : "guest call stack cleanup failed after: " +
                                      call_error);
            return false;
        }
        if (!call_succeeded) {
            if (trace_call)
                std::fprintf(stderr, "CE fail fn=0x%llx err=%.200s\n",
                             (unsigned long long)function,
                             call_error.c_str());
            SetError(error, std::move(call_error));
            return false;
        }
        *result = captured;
        if (trace_call)
            std::fprintf(stderr, "CE success fn=0x%llx x0=0x%llx\n",
                         (unsigned long long)function,
                         (unsigned long long)captured.x0);
        if (execution_telemetry_)
            execution_telemetry_->Publish(
                WorkerExecutionPhase::kCallSuccess, true, jit_->GetPC());
        execution_scope.succeeded = true;
        telemetry_scope.MarkSucceeded();
        return true;
    }

    void RequestHalt() {
        if (jit_ != nullptr)
            jit_->HaltExecution(Dynarmic::HaltReason::UserDefined1);
    }
    std::uint64_t RegisterValue(std::size_t index) const {
        return jit_ != nullptr && index < 31 ? jit_->GetRegister(index) : 0;
    }
    std::uint64_t ProgramCounter() const {
        return jit_ != nullptr ? jit_->GetPC() : 0;
    }
    std::uint64_t StackPointer() const {
        return jit_ != nullptr ? jit_->GetSP() : 0;
    }
    std::uint64_t InstructionsExecuted() const {
        return budget_.executed;
    }
    std::uint64_t StackBase() const { return stack_; }
    std::uint64_t StackTop() const { return stack_ + stack_size_; }
    std::uint64_t ThreadPointer() const { return thread_pointer_; }
    Aarch64MemoryAccessCapture MemoryAccessCapture() const {
        return memory_access_capture_;
    }

    std::optional<std::uint32_t> MemoryReadCode(
        std::uint64_t address) override {
        if (call_telemetry_active_)
            ++last_call_telemetry_.memory_read_code_invocations;
        if (address == kTerminalAddress) return kTerminalBreak;
        const auto execution_breakpoint = std::find_if(
            execution_breakpoints_.begin(), execution_breakpoints_.end(),
            [address](const ExecutionBreakpoint& breakpoint) {
                return breakpoint.address == address;
            });
        if (execution_breakpoint != execution_breakpoints_.end())
            return kTerminalBreak;
        if (memory_capture_config_.breakpoint_address != 0 &&
            address == memory_capture_config_.breakpoint_address)
            return kTerminalBreak;
        std::uint32_t value = 0;
        if (address >= imports_->guest_base() &&
            address < imports_->guest_base() + imports_->code_size()) {
            if (imports_->ReadCode(address, &value, sizeof(value))) return armr::guest_counter::decoder_word(value);
        } else if (modules_->ReadCode(address, &value, sizeof(value))) {
            return armr::guest_counter::decoder_word(value);
        } else if (heap_ != nullptr && heap_->IsExecutable(address) &&
                   heap_->Read(address, &value, sizeof(value))) {
            // A guest PROT_EXEC mmap/mprotect page outside any loaded module:
            // packers (pglarmor, il2cpp trampolines, VMP) decrypt code into
            // anonymous memory and jump into it, so the JIT may fetch from it.
            return armr::guest_counter::decoder_word(value);
        }
        // A `blr`/`br` into the null page is a call on a never-constructed
        // vtable slot (e.g. Dac+0x198, the SL buffer-queue interface that
        // PlatformAudioInitAndroid leaves 0 when its earlier SL step fails).
        // Data reads already demand-zero; making the call target a `ret`
        // turns the null virtual into a benign no-op instead of aborting the
        // whole session. Evidence stays visible in the log.
        if (address < 0x10000ULL) {
            static std::size_t null_code_calls = 0;
            if (null_code_calls < 12) {
                ++null_code_calls;
                std::fprintf(stderr,
                             "ISOMR_NULL_CALL target=%llx lr=%llx\n",
                             static_cast<unsigned long long>(address),
                             static_cast<unsigned long long>(
                                 jit_ != nullptr ? jit_->GetRegister(30)
                                                 : 0));
                std::fflush(stderr);
            }
            return 0xd65f03c0U;  // ret
        }
        Abort("guest instruction fetch touched an invalid range");
        return std::nullopt;
    }

    std::uint8_t MemoryRead8(std::uint64_t address) override {
        if (full_call_telemetry_active_)
            ++last_call_telemetry_.scalar_read_invocations;
        const auto sample = BeginMemoryCallback(true, address);
        const std::uint8_t value = Read<std::uint8_t>(address);
        FinishMemoryCallback(sample);
        return value;
    }
    std::uint16_t MemoryRead16(std::uint64_t address) override {
        if (full_call_telemetry_active_)
            ++last_call_telemetry_.scalar_read_invocations;
        const auto sample = BeginMemoryCallback(true, address);
        const std::uint16_t value = Read<std::uint16_t>(address);
        FinishMemoryCallback(sample);
        return value;
    }
    std::uint32_t MemoryRead32(std::uint64_t address) override {
        if (full_call_telemetry_active_)
            ++last_call_telemetry_.scalar_read_invocations;
        const auto sample = BeginMemoryCallback(true, address);
        const std::uint32_t value = Read<std::uint32_t>(address);
        FinishMemoryCallback(sample);
        return value;
    }
    std::uint64_t MemoryRead64(std::uint64_t address) override {
        if (full_call_telemetry_active_)
            ++last_call_telemetry_.scalar_read_invocations;
        const auto sample = BeginMemoryCallback(true, address);
        const std::uint64_t value = Read<std::uint64_t>(address);
        FinishMemoryCallback(sample);
        return value;
    }
    A64::Vector MemoryRead128(std::uint64_t address) override {
        if (full_call_telemetry_active_)
            ++last_call_telemetry_.vector_read_invocations;
        const auto sample = BeginMemoryCallback(true, address);
        A64::Vector value{};
        if (!forensic_memory_callbacks_) {
            if (!ReadFastMemory(address, value.data(), sizeof(value)))
                Abort("guest vector read touched an invalid range");
            FinishMemoryCallback(sample);
            return value;
        }
        std::uint64_t watched_generation = 0;
        if (!ReadMemory(address, value.data(), sizeof(value),
                        &watched_generation)) {
            Abort("guest vector read touched an invalid range");
        } else {
            CaptureMemoryAccess(Aarch64MemoryCaptureAccess::kRead, address,
                                value.data(), sizeof(value),
                                watched_generation);
        }
        FinishMemoryCallback(sample);
        return value;
    }
    void MemoryWrite8(std::uint64_t address, std::uint8_t value) override {
        const auto sample = BeginWriteCallback(address, false);
        Write(address, value);
        FinishMemoryCallback(sample);
    }
    void MemoryWrite16(std::uint64_t address, std::uint16_t value) override {
        const auto sample = BeginWriteCallback(address, false);
        Write(address, value);
        FinishMemoryCallback(sample);
    }
    void MemoryWrite32(std::uint64_t address, std::uint32_t value) override {
        const auto sample = BeginWriteCallback(address, false);
        Write(address, value);
        FinishMemoryCallback(sample);
    }
    void MemoryWrite64(std::uint64_t address, std::uint64_t value) override {
        const auto sample = BeginWriteCallback(address, false);
        Write(address, value);
        FinishMemoryCallback(sample);
    }
    void MemoryWrite128(std::uint64_t address, A64::Vector value) override {
        const auto sample = BeginWriteCallback(address, false);
        if (!forensic_memory_callbacks_) {
            if (!WriteFastMemory(address, value.data(), sizeof(value)))
                Abort("guest vector write touched an invalid range");
            FinishMemoryCallback(sample);
            return;
        }
        std::uint64_t watched_generation = 0;
        if (!WriteMemory(address, value.data(), sizeof(value),
                         &watched_generation)) {
            Abort("guest vector write touched an invalid range");
        } else {
            CaptureMemoryAccess(Aarch64MemoryCaptureAccess::kWrite, address,
                                value.data(), sizeof(value),
                                watched_generation);
        }
        FinishMemoryCallback(sample);
    }
    bool MemoryWriteExclusive8(std::uint64_t address, std::uint8_t value,
                               std::uint8_t expected) override {
        const auto sample = BeginWriteCallback(address, true);
        const bool written = ExclusiveWrite(address, value, expected);
        FinishMemoryCallback(sample);
        return written;
    }
    bool MemoryWriteExclusive16(std::uint64_t address, std::uint16_t value,
                                std::uint16_t expected) override {
        const auto sample = BeginWriteCallback(address, true);
        const bool written = ExclusiveWrite(address, value, expected);
        FinishMemoryCallback(sample);
        return written;
    }
    bool MemoryWriteExclusive32(std::uint64_t address, std::uint32_t value,
                                std::uint32_t expected) override {
        const auto sample = BeginWriteCallback(address, true);
        const bool written = ExclusiveWrite(address, value, expected);
        FinishMemoryCallback(sample);
        return written;
    }
    bool MemoryWriteExclusive64(std::uint64_t address, std::uint64_t value,
                                std::uint64_t expected) override {
        const auto sample = BeginWriteCallback(address, true);
        const bool written = ExclusiveWrite(address, value, expected);
        FinishMemoryCallback(sample);
        return written;
    }
    bool MemoryWriteExclusive128(std::uint64_t address, A64::Vector value,
                                 A64::Vector expected) override {
        const auto sample = BeginWriteCallback(address, true);
        A64::Vector current{};
        if (!ReadMemory(address, current.data(), sizeof(current)) ||
            current != expected) {
            FinishMemoryCallback(sample);
            return false;
        }
        if (WriteMemory(address, value.data(), sizeof(value))) {
            FinishMemoryCallback(sample);
            return true;
        }
        Abort("guest exclusive vector write touched an invalid range");
        FinishMemoryCallback(sample);
        return false;
    }
    void InterpreterFallback(std::uint64_t address, std::size_t) override {
        StopOrAbort(address, "guest instruction required interpreter fallback");
    }
    void CallSVC(std::uint32_t immediate) override {
        std::optional<std::chrono::steady_clock::time_point> telemetry_start;
        Aarch64SvcCategory telemetry_category =
            Aarch64SvcCategory::kOther;
        const std::optional<std::string_view> telemetry_import_name =
            svc_category_telemetry_active_
                ? imports_->NameForImmediate(immediate)
                : std::nullopt;
        if (call_telemetry_active_) {
            ++last_call_telemetry_.svc_invocations;
            if (full_call_telemetry_active_ ||
                svc_category_telemetry_active_)
                telemetry_start = std::chrono::steady_clock::now();
        }
        Aarch64ImportRegistry::Registers registers{};
        const auto fp_inputs=imports_->ScalarFpInputs(immediate);
        if (fp_inputs) {
            // Pure FP routines mutate V0 only. Still preserve the real
            // integer arguments, platform register and LR for the journal.
            for (std::size_t i=0;i<3;++i) registers[i]=jit_->GetRegister(i);
            registers.platform_register=jit_->GetRegister(18);
            registers.callee_saved_general[11]=jit_->GetRegister(30);
            for (std::size_t i=0;i<fp_inputs;++i) registers.vector[i]=jit_->GetVector(i);
        } else {
            for (std::size_t index = 0; index < registers.size(); ++index) {
                registers[index] = jit_->GetRegister(index);
                registers.vector[index] = jit_->GetVector(index);
            }
            for (std::size_t index = 0;
                 index < registers.callee_saved_general.size(); ++index)
                registers.callee_saved_general[index] =
                    jit_->GetRegister(index + 19);
            registers.platform_register = jit_->GetRegister(18);
            for (std::size_t index = 0;
                 index < registers.callee_saved_vector.size(); ++index)
                registers.callee_saved_vector[index] =
                    jit_->GetVector(index + 8);
            registers.stack_pointer = jit_->GetSP();
        }
        if (svc_category_telemetry_active_ && telemetry_import_name &&
            *telemetry_import_name == "clock_gettime") {
            const std::uint64_t clock_id = registers[0];
            if (clock_id <
                last_call_telemetry_.clock_gettime_clock_ids.size()) {
                ++last_call_telemetry_.clock_gettime_clock_ids[
                    static_cast<std::size_t>(clock_id)];
            } else {
                ++last_call_telemetry_.clock_gettime_unknown_clock_ids;
            }
        }
        registers.nanosleep_requested_duration_diagnostic.Reset(
            telemetry_import_name &&
            *telemetry_import_name == "nanosleep");
        if (svc_category_telemetry_active_)
            telemetry_category = ClassifySvcCategory(
                telemetry_import_name, registers[0],
                registers[2]);
        std::string error;
        bool dispatched = false;
        if (immediate == 0) {
            // A real AArch64 Linux syscall uses the number in x8 and x0-x5
            // arguments. Preserve the distinction from a named libc syscall
            // wrapper: the raw ABI returns negative errno and does not write
            // userspace errno. Only the modeled guest services may execute.
            Aarch64ImportRegistry::Registers sysregs = registers;
            sysregs.raw_kernel_syscall = true;
            sysregs[0] = jit_->GetRegister(8);
            for (std::size_t arg = 0; arg < 6; ++arg)
                sysregs[arg + 1] = registers[arg];
            // futex (98) is where a single-threaded loader can park forever;
            // log its pc/lr/args so the blocking call site is identifiable.
            if (sysregs[0] == 98) {
                static std::size_t futex_log_count = 0;
                if (futex_log_count++ < 20) {
                    std::fprintf(stderr,
                                 "ISOMR_SVC_FUTEX pc=0x%llx lr=0x%llx "
                                 "addr=0x%llx op=0x%llx val=0x%llx to=0x%llx\n",
                                 (unsigned long long)jit_->GetPC(),
                                 (unsigned long long)jit_->GetRegister(30),
                                 (unsigned long long)sysregs[1],
                                 (unsigned long long)sysregs[2],
                                 (unsigned long long)sysregs[3],
                                 (unsigned long long)sysregs[4]);
                    if ((sysregs[2] & 0x7f) == 0)  // FUTEX_WAIT: dump call chain
                        std::fprintf(stderr, "ISOMR_SVC_FUTEX_FRAMES %s\n",
                                     DescribeFrameChain().c_str());
                }
            }
            {
                native_import_probe::DispatchScope probe(immediate);
                dispatched = imports_->Dispatch("syscall", &sysregs, &error);
            }
            if (dispatched) {
                registers[0] = sysregs[0];
            } else if (error.empty()) {
                error = "unsupported raw AArch64 svc #0 syscall nr=" +
                        std::to_string(sysregs[0]);
            }
        } else {
            {
                native_import_probe::DispatchScope probe(immediate);
                dispatched = imports_->Dispatch(immediate, &registers, &error);
            }
        }
        if (!dispatched) {
            error += " x0-producer=" +
                     DescribeX0Producer(jit_->GetRegister(30));
            error += " heap-registers=" + DescribeHeapRegisters();
            error += " frame-chain=" + DescribeFrameChain();
            Abort(error.empty() ? "guest import dispatch failed" : error);
            FinishSvcTelemetry(telemetry_start, telemetry_category,
                               telemetry_import_name, immediate);
            return;
        }
        if (ObserveProcessExitCancellation()) {
            FinishSvcTelemetry(telemetry_start, telemetry_category,
                               telemetry_import_name, immediate);
            return;
        }
        if (fp_inputs) {
            // Follow the original Rust implementation and normal dispatch,
            // diagnostics and process cancellation; never expose other lanes
            // to a writer or skip an application-visible side effect.
            jit_->SetVector(0,registers.vector[0]);
            FinishSvcTelemetry(telemetry_start,telemetry_category,telemetry_import_name,immediate);
            return;
        }
        if (registers[0] == 0 &&
            registers.nanosleep_requested_duration_diagnostic.result)
            last_call_telemetry_.svc_imports.
                AccumulateSuccessfulNanosleepRequest(
                    immediate,
                    *registers.nanosleep_requested_duration_diagnostic.result);
        // Choreographer callbacks use the same ARM64 CPU, TLS and stack
        // as the polling Android thread, never a host function pointer.
        // Use the normal executable-guest validation below for the entry.
        if (registers.frame_call.pending) {
            if (frame_returns_.size()>=16 || !registers.frame_call.return_cell ||
                registers.frame_call.pc%4 != 0 || registers.non_local_return.requested) {
                Abort("invalid or excessively nested Android frame callback");return;
            }
            const auto& call=registers.frame_call;
            frame_returns_.push_back({registers.callee_saved_general[11], registers.stack_pointer,
                                      call.fd_runtime, static_cast<std::int32_t>(call.arg0), call.fd_generation});
            registers[0]=call.arg0; registers[1]=call.arg1;
            if (call.fd_runtime) registers[2]=call.arg2;
            registers.callee_saved_general[11]=registers.frame_call.return_cell;
            registers.non_local_return={true,registers.frame_call.pc,registers.stack_pointer};
        } else if (registers.frame_call.completed) {
            if (frame_returns_.empty() || frame_returns_.back().sp!=registers.stack_pointer) {
                Abort("Android frame callback has no matching polling stack");return;
            }
            const auto& pending=frame_returns_.back();
            if (pending.runtime && !armr_rt_finish_looper_fd_callback(pending.runtime, pending.fd,
                    pending.generation, static_cast<std::int32_t>(registers[0]))) {
                Abort("native looper fd callback could not be retired");return;
            }
            registers.callee_saved_general[11]=pending.lr;
            frame_returns_.pop_back();
            registers[0]=static_cast<std::uint64_t>(static_cast<std::int64_t>(-2));
            // The private import cell's normal RET resumes the original poll.
        }
        if (registers.non_local_return.requested) {
            std::uint32_t instruction = 0;
            const std::uint64_t resumed_sp =
                registers.non_local_return.stack_pointer;
            if ((resumed_sp & 15U) != 0 || resumed_sp < stack_ ||
                resumed_sp > stack_ + stack_size_ ||
                !modules_->ReadCode(
                    registers.non_local_return.program_counter,
                    &instruction, sizeof(instruction))) {
                Abort("guest non-local return target is invalid");
                FinishSvcTelemetry(telemetry_start, telemetry_category,
                                   telemetry_import_name, immediate);
                return;
            }
        }
        for (std::size_t index = 0; index < registers.size(); ++index) {
            jit_->SetRegister(index, registers[index]);
            jit_->SetVector(index, registers.vector[index]);
        }
        for (std::size_t index = 0;
             index < registers.callee_saved_general.size(); ++index)
            jit_->SetRegister(index + 19,
                              registers.callee_saved_general[index]);
        jit_->SetRegister(18, registers.platform_register);
        for (std::size_t index = 0;
             index < registers.callee_saved_vector.size(); ++index)
            jit_->SetVector(index + 8,
                            registers.callee_saved_vector[index]);
        if (registers.non_local_return.requested) {
            jit_->SetSP(registers.non_local_return.stack_pointer);
            jit_->SetPC(registers.non_local_return.program_counter);
        }
        FinishSvcTelemetry(telemetry_start, telemetry_category,
                           telemetry_import_name, immediate);
    }
    void ExceptionRaised(std::uint64_t address,
                         A64::Exception exception) override {
        const auto execution_breakpoint = std::find_if(
            execution_breakpoints_.begin(), execution_breakpoints_.end(),
            [address](const ExecutionBreakpoint& breakpoint) {
                return breakpoint.address == address;
            });
        if (execution_breakpoint != execution_breakpoints_.end() &&
            execution_breakpoint->callback &&
            std::this_thread::get_id() ==
                execution_breakpoint_owner_thread_) {
            pending_execution_breakpoint_address_ = address;
            jit_->HaltExecution(Dynarmic::HaltReason::MemoryAbort);
            return;
        }
        const std::string failure =
            std::string("guest raised an exception: ") +
            ExceptionName(exception) + " target=" +
            DescribeExceptionTarget(address) + " target-address=" +
            HexAddress(address) + " link=" +
            DescribeExceptionTarget(jit_->GetRegister(30)) +
            " link-address=" + HexAddress(jit_->GetRegister(30)) +
            " link-module=" + [&] {
                const auto resolved =
                    modules_->ResolveCodeAddress(jit_->GetRegister(30));
                return resolved ? (resolved->module + "+" +
                                   std::to_string(resolved->offset))
                                : std::string("unmapped");
            }() +
            " sp=" + HexAddress(jit_->GetSP()) +
            " x0dump=[" + [&] {
                std::string dump;
                const std::uint64_t obj = jit_->GetRegister(0);
                if (obj == 0) return std::string("null") + "]";
                for (std::uint64_t off = 0; off < 64; off += 8) {
                    std::uint64_t word = 0;
                    if (!ReadMemory(obj + off, &word, sizeof(word), nullptr))
                        dump += " ?";
                    else
                        dump += " " + HexAddress(word);
                }
                return dump + " ]";
            }() +
            " stack=[" + [&] {
                std::string dump;
                const std::uint64_t sp = jit_->GetSP();
                for (std::uint64_t off = 0; off < 128; off += 8) {
                    std::uint64_t word = 0;
                    if (ReadMemory(sp + off, &word, sizeof(word), nullptr) ||
                        ReadMemory(sp + off, &word, sizeof(word), nullptr))
                        dump += (off != 0 ? std::string(" ") : std::string()) + HexAddress(word);
                    else
                        dump += " ?";
                }
                return dump;
            }() +
            " vmobj=[" + [&] {
                // The Nimble init path passes the guest JavaVM in a stack
                // slot; dump its first words to expose the function table.
                std::string dump;
                const std::uint64_t candidate = 0x710000000760ULL;
                {
                    std::uint64_t probe = 0;
                    if (!ReadMemory(candidate, &probe, sizeof(probe),
                                    nullptr)) {
                        return std::string("vm-unreadable");
                    }
                }
                dump += "vm@0x710000000760: ";
                for (std::uint64_t off = 0; off < 64; off += 8) {
                    std::uint64_t word = 0;
                    if (!ReadMemory(candidate + off, &word, sizeof(word),
                                    nullptr))
                        dump += "? ";
                    else
                        dump += HexAddress(word) + " ";
                }
                return dump;
            }() +
            " fp=" + HexAddress(jit_->GetRegister(29)) +
            " x19glob=[" + [&] {
                std::string dump;
                const std::uint64_t page = jit_->GetRegister(19);
                if (page == 0) return std::string("x19-null") + "]";
                for (std::uint64_t off = 0; off < 256; off += 8) {
                    std::uint64_t word = 0;
                    if (!ReadMemory(page + 0xd28 - 0x40 + off, &word,
                                    sizeof(word), nullptr)) {
                        dump += " ? ";
                        continue;
                    }
                    if (word != 0)
                        dump += HexAddress(word) + " ";
                    else
                        dump += "0 ";
                }
                return dump;
            }() +
            " x0vtbl=[" + [&] {
                std::string dump;
                const std::uint64_t obj = jit_->GetRegister(0);
                if (obj == 0) return std::string("null");
                std::uint64_t vtable = 0;
                if (!ReadMemory(obj, &vtable, sizeof(vtable), nullptr))
                    return std::string("unreadable");
                dump += HexAddress(vtable) + " entries:";
                for (std::uint64_t slot = 0; slot < 8; ++slot) {
                    std::uint64_t fn = 0;
                    if (!ReadMemory(vtable + slot * 8, &fn, sizeof(fn), nullptr)) {
                        dump += " ?";
                        continue;
                    }
                    dump += " " + HexAddress(fn);
                }
                return dump;
            }() +
            " x0data=[" + [&] {
                std::string dump;
                const std::uint64_t obj = jit_->GetRegister(0);
                if (obj == 0) return std::string("null");
                for (std::uint64_t off = 8; off < 72; off += 8) {
                    std::uint64_t word = 0;
                    if (!ReadMemory(obj + off, &word, sizeof(word), nullptr)) {
                        dump += " ?";
                        continue;
                    }
                    dump += " " + HexAddress(word);
                }
                return dump;
            }() +
            " x0obj=[" + [&] {
                std::string dump;
                const std::uint64_t obj = jit_->GetRegister(0);
                if (obj == 0) return std::string("null") + "]";
                for (std::uint64_t off = 0; off < 64; off += 8) {
                    std::uint64_t word = 0;
                    if (!ReadMemory(obj + off, &word, sizeof(word), nullptr)) {
                        dump += "? ";
                        continue;
                    }
                    dump += (off ? " " : "") + HexAddress(word);
                }
                return dump;
            }() + "]" +
            [&] {
                std::string regs;
                for (unsigned r = 0; r <= 30; ++r)
                    regs += " x" + std::to_string(r) + "=" +
                            HexAddress(jit_->GetRegister(r));
                return regs;
            }() +
            " thread=" +
            HexAddress(static_cast<std::uint64_t>(
                std::hash<std::thread::id>{}(std::this_thread::get_id()))) +
            " dispatch-seq=" +
            std::to_string(
                imports_->CurrentDispatchSequenceForCurrentThread()
                    .value_or(0)) +
            " last-import=" +
            std::string(imports_->LastDispatchedNameForCurrentThread()
                            .value_or("none")) +
            " recent-imports=" +
            [&] {
                const std::string recent =
                    imports_->RecentDispatchedNamesForCurrentThread(64);
                return recent.empty() ? std::string("none") : recent;
            }() +
            " recent-jni=" +
            [&] {
                const std::string recent =
                    imports_->RecentJniDispatchedNamesForCurrentThread(8);
                return recent.empty() ? std::string("none") : recent;
            }() +
            " last-jni-note=" +
            std::string(imports_->LastJniSemanticNoteForCurrentThread()
                            .value_or("none")) +
            " last-jni-seq=" +
            std::to_string(
                imports_->LastJniDispatchSequenceForCurrentThread()
                    .value_or(0)) +
            " recent-jni-notes=" +
            [&] {
                const std::string recent =
                    imports_->RecentJniSemanticNotesForCurrentThread(64);
                return recent.empty() ? std::string("none") : recent;
            }() +
            " recent-notes=" +
            [&] {
                const std::string recent =
                    imports_->RecentSemanticNotesForCurrentThread(8);
                return recent.empty() ? std::string("none") : recent;
            }() +
            " all-thread-imports=" +
            [&] {
                const std::string recent =
                    imports_->RecentDispatchJournal(64);
                return recent.empty() ? std::string("none") : recent;
            }() +
            " branch=" + DescribeNullBranch(jit_->GetRegister(30)) +
            " read-chain=" +
            DescribeNullReadChain(jit_->GetRegister(30)) +
            " registers=" + DescribeGeneralRegisters() +
            " heap-register-words=" + DescribeHeapRegisters() +
            " heap-register-ranges=" + DescribeHeapRegisterRanges() +
            " stack-words=" + DescribeStackWords() +
            " frame-chain=" + DescribeFrameChain();
        StopOrAbort(address, failure.c_str());
    }
    void AddTicks(std::uint64_t ticks) override {
        g_armr_instructions_executed.fetch_add(
            ticks, std::memory_order_relaxed);
        if (call_telemetry_active_) {
            const std::uint64_t current =
                last_call_telemetry_.translated_ticks;
            last_call_telemetry_.translated_ticks =
                ticks > UINT64_MAX - current ? UINT64_MAX : current + ticks;
        }
        armr_cpu_charge(&budget_, ticks);
    }
    std::uint64_t GetTicksRemaining() override {
        return budget_.slice;
    }
    std::uint64_t GetCNTPCT() override {
        if (full_call_telemetry_active_)
            ++last_call_telemetry_.cntpct_invocations;
        return armr_cpu_host_counter_ns_v1();
    }

private:
    bool ReadExecutableInstruction(std::uint64_t address,
                                   std::uint32_t* instruction) const {
        if (instruction == nullptr) return false;
        if (address >= imports_->guest_base() &&
            address < imports_->guest_base() + imports_->code_size())
            return imports_->ReadCode(address, instruction,
                                      sizeof(*instruction));
        return modules_->ReadCode(address, instruction,
                                  sizeof(*instruction));
    }

    bool BeginCallTelemetry() {
        call_telemetry_active_ =
            telemetry_mode_ != Aarch64CallTelemetryMode::kOff;
        if (!call_telemetry_active_) return false;
        full_call_telemetry_active_ =
            telemetry_mode_ == Aarch64CallTelemetryMode::kFull;
        svc_category_telemetry_active_ =
            telemetry_mode_ == Aarch64CallTelemetryMode::kSvcCategory;
        last_call_telemetry_ = {};
        last_call_telemetry_.enabled = true;
        last_call_telemetry_.mode = telemetry_mode_;
        if (full_call_telemetry_active_) {
            try {
                last_call_telemetry_.guest_pc_histogram =
                    std::make_shared<
                        std::array<Aarch64GuestPcTelemetry, 64>>();
            } catch (...) {
                // Guest-PC telemetry is diagnostic only. Full-call counters
                // remain authoritative if bounded storage cannot be created.
            }
        }
        if (svc_category_telemetry_active_) {
            try {
                std::vector<std::string_view> import_names;
                import_names.reserve(imports_->size());
                for (std::size_t index = 0; index < imports_->size(); ++index) {
                    const auto name = imports_->NameForImmediate(
                        static_cast<std::uint32_t>(index + 1));
                    if (!name) {
                        import_names.clear();
                        break;
                    }
                    import_names.push_back(*name);
                }
                if (!import_names.empty())
                    (void)last_call_telemetry_.svc_imports.Prepare(
                        import_names);
            } catch (...) {
                // Import telemetry is diagnostic only. Category totals remain
                // authoritative if stable storage cannot be prepared.
            }
        }
        memory_callback_ordinal_ = 0;
        call_wall_start_ = std::chrono::steady_clock::now();
        call_cpu_start_available_ =
            ReadCurrentThreadCpuTime(&call_cpu_start_);
        call_heap_metadata_start_ =
            GuestHeap::GlobalMetadataGenerationAdvanceCount();
        return true;
    }

    void FinishCallTelemetry(bool succeeded) {
        const auto wall_end = std::chrono::steady_clock::now();
        std::uint64_t cpu_end = 0;
        const bool cpu_end_available = ReadCurrentThreadCpuTime(&cpu_end);
        last_call_telemetry_.result_state =
            succeeded ? Aarch64GuestCallResultState::kSucceeded
                      : Aarch64GuestCallResultState::kFailed;
        last_call_telemetry_.completion_sequence =
            ++call_telemetry_completion_sequence_;
        last_call_telemetry_.wall_time_ns =
            static_cast<std::uint64_t>(
                std::chrono::duration_cast<std::chrono::nanoseconds>(
                    wall_end - call_wall_start_)
                    .count());
        last_call_telemetry_.thread_cpu_time_available =
            call_cpu_start_available_ && cpu_end_available &&
            cpu_end >= call_cpu_start_;
        if (last_call_telemetry_.thread_cpu_time_available)
            last_call_telemetry_.thread_cpu_time_100ns =
                cpu_end - call_cpu_start_;
        last_call_telemetry_.heap_metadata_generation_advances =
            GuestHeap::MetadataGenerationAdvanceDelta(
                call_heap_metadata_start_,
                GuestHeap::GlobalMetadataGenerationAdvanceCount());
        if (report_import_cost_ && svc_category_telemetry_active_ &&
            last_call_telemetry_.svc_invocations>=256) {
            // Constant storage and at most one line per rank. Avoid logging
            // runtime addresses or contents even for nonstandard import names.
            std::array<const Aarch64SvcImportTelemetry*,6> top{};
            for (const auto& entry:last_call_telemetry_.svc_imports.entries()) {
                if (!entry.invocations) continue;
                auto* value=&entry;
                for (auto& current:top) {
                    if (!current || value->wall_time_ns>current->wall_time_ns) {
                        std::swap(value,current);
                        if (!value) break;
                    }
                }
            }
            const auto ms=[](std::uint64_t ns){return static_cast<double>(ns)/1e6;};
            std::printf("ARMR_IMPORT_COST total_calls=%llu total_svc_ms=%.3f total_wall_ms=%.3f\n",
                static_cast<unsigned long long>(last_call_telemetry_.svc_invocations),
                ms(last_call_telemetry_.svc_wall_time_ns),ms(last_call_telemetry_.wall_time_ns));
            unsigned rank=0;
            for (const auto* row:top) {
                if (!row) break;
                const auto plain=[](unsigned char c){return (c>='a' && c<='z') ||
                    (c>='A' && c<='Z') || (c>='0' && c<='9') || c=='_';};
                const bool named=!row->name.empty() && row->name.size()<=96 &&
                    std::all_of(row->name.begin(),row->name.end(),plain);
                std::printf("ARMR_IMPORT_COST rank=%u name=%s calls=%llu inclusive_ms=%.3f max_ms=%.3f\n",
                    ++rank,named?row->name.c_str():"other",
                    static_cast<unsigned long long>(row->invocations),
                    ms(row->wall_time_ns),ms(row->max_wall_time_ns));
            }
            std::fflush(stdout);
        }
        if (!full_call_telemetry_active_) {
            call_telemetry_active_ = false;
            full_call_telemetry_active_ = false;
            svc_category_telemetry_active_ = false;
            return;
        }
        const char* result = succeeded ? "success" : "failure";
        std::printf(
            "ISOMR_AARCH64_CALL_TELEMETRY result=%s halt=0x%llx wall-ns=%llu cpu-available=%u cpu-100ns=%llu ticks=%llu runs=%llu code-reads=%llu scalar-reads=%llu vector-reads=%llu writes=%llu exclusive-writes=%llu svc=%llu svc-wall-ns=%llu cntpct=%llu heap-reads=%llu module-reads=%llu heap-writes=%llu module-writes=%llu heap-read-cache-hits=%llu heap-read-cache-validations=%llu heap-write-cache-hits=%llu heap-write-cache-validations=%llu heap-metadata-advances=%llu memory-samples=%llu memory-sample-wall-ns=%llu\n",
            result,
            static_cast<unsigned long long>(
                last_call_telemetry_.halt_reason),
            static_cast<unsigned long long>(
                last_call_telemetry_.wall_time_ns),
            last_call_telemetry_.thread_cpu_time_available ? 1U : 0U,
            static_cast<unsigned long long>(
                last_call_telemetry_.thread_cpu_time_100ns),
            static_cast<unsigned long long>(
                last_call_telemetry_.translated_ticks),
            static_cast<unsigned long long>(
                last_call_telemetry_.jit_run_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.memory_read_code_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.scalar_read_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.vector_read_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.write_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.exclusive_write_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.svc_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.svc_wall_time_ns),
            static_cast<unsigned long long>(
                last_call_telemetry_.cntpct_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.heap_read_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.module_read_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.heap_write_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.module_write_invocations),
            static_cast<unsigned long long>(
                last_call_telemetry_.heap_read_cache_hits),
            static_cast<unsigned long long>(
                last_call_telemetry_.heap_read_cache_validations),
            static_cast<unsigned long long>(
                last_call_telemetry_.heap_write_cache_hits),
            static_cast<unsigned long long>(
                last_call_telemetry_.heap_write_cache_validations),
            static_cast<unsigned long long>(
                last_call_telemetry_.heap_metadata_generation_advances),
            static_cast<unsigned long long>(
                last_call_telemetry_.memory_callback_timing_samples),
            static_cast<unsigned long long>(
                last_call_telemetry_.memory_callback_sample_wall_time_ns));
        call_telemetry_active_ = false;
        full_call_telemetry_active_ = false;
        svc_category_telemetry_active_ = false;
    }

    std::optional<std::chrono::steady_clock::time_point>
    BeginMemoryCallback(bool read, std::uint64_t address) {
        if (!full_call_telemetry_active_) return std::nullopt;
        const bool heap = heap_->ContainsAddress(address);
        if (read) {
            if (heap)
                ++last_call_telemetry_.heap_read_invocations;
            else
                ++last_call_telemetry_.module_read_invocations;
        } else if (heap) {
            ++last_call_telemetry_.heap_write_invocations;
        } else {
            ++last_call_telemetry_.module_write_invocations;
        }
        ++memory_callback_ordinal_;
        if ((memory_callback_ordinal_ & 1023U) != 0) return std::nullopt;
        ++last_call_telemetry_.memory_callback_timing_samples;
        return std::chrono::steady_clock::now();
    }

    std::optional<std::chrono::steady_clock::time_point>
    BeginWriteCallback(std::uint64_t address, bool exclusive) {
        if (full_call_telemetry_active_) {
            ++last_call_telemetry_.write_invocations;
            if (exclusive)
                ++last_call_telemetry_.exclusive_write_invocations;
        }
        return BeginMemoryCallback(false, address);
    }

    void FinishMemoryCallback(
        const std::optional<std::chrono::steady_clock::time_point>& start) {
        if (!start) return;
        last_call_telemetry_.memory_callback_sample_wall_time_ns +=
            static_cast<std::uint64_t>(
                std::chrono::duration_cast<std::chrono::nanoseconds>(
                    std::chrono::steady_clock::now() - *start)
                    .count());
    }

    void FinishSvcTelemetry(
        const std::optional<std::chrono::steady_clock::time_point>& start,
        Aarch64SvcCategory category,
        std::optional<std::string_view> import_name,
        std::uint32_t immediate) {
        if (!start) return;
        const std::uint64_t wall_time_ns = static_cast<std::uint64_t>(
            std::chrono::duration_cast<std::chrono::nanoseconds>(
                std::chrono::steady_clock::now() - *start)
                .count());
        last_call_telemetry_.svc_wall_time_ns += wall_time_ns;
        if (svc_category_telemetry_active_) {
            Aarch64SvcCategoryTelemetry& bucket =
                last_call_telemetry_.svc_categories[
                    static_cast<std::size_t>(category)];
            ++bucket.invocations;
            bucket.wall_time_ns += wall_time_ns;
            if (import_name)
                AccumulateAarch64SvcImportTelemetry(
                    &last_call_telemetry_, immediate, wall_time_ns);
        }
    }

    struct ReadTrace {
        std::uint64_t address = 0;
        std::uint64_t value = 0;
        std::size_t width = 0;
        std::uint64_t program_counter = 0;
        std::uint64_t link_register = 0;
        std::uint64_t stack_pointer = 0;
        std::uint64_t frame_pointer = 0;
    };

    struct WriteTrace {
        std::uint64_t address = 0;
        std::uint64_t value = 0;
        std::size_t width = 0;
        std::uint64_t program_counter = 0;
    };

    std::string Describe(std::uint32_t kind, std::uint64_t value) const {
        ArmrCpuSnapshot snapshot{};
        snapshot.base = stack_;
        snapshot.top = stack_ + stack_size_;
        if (jit_) {
            const auto regs = jit_->GetRegisters();
            std::copy_n(regs.begin(), 31, snapshot.x);
            snapshot.sp = jit_->GetSP();
        }
        std::string text;
        armr_cpu_describe(
            &snapshot, heap_->get(), modules_->get(), imports_->get(), kind, value,
            [](void* ctx, const char* data, std::size_t length) {
                auto& out = *static_cast<std::string*>(ctx);
                try { out.assign(data, length); } catch (...) { out.clear(); }
            }, &text);
        return text.empty() ? "unavailable" : text;
    }
    std::string DescribeExceptionTarget(std::uint64_t value) const {
        return Describe(0, value);
    }
    std::string DescribeDataAddress(std::uint64_t value) const {
        return Describe(1, value);
    }
    std::string DescribeCodeAddress(std::uint64_t value) const {
        return Describe(3, value);
    }
    std::string DescribeCodeWindow(std::uint64_t value) const {
        return Describe(4, value);
    }
    std::string DescribeLiveRegisterMatch(std::uint64_t value) const {
        return Describe(5, value);
    }
    std::string DescribeHeapRegisters() const {
        return Describe(6, 0);
    }
    std::string DescribeHeapRegisterRanges() const {
        return Describe(7, 0);
    }
    std::string DescribeFrameChain() const {
        return Describe(8, 0);
    }
    std::string DescribeGeneralRegisters() const {
        return Describe(9, 0);
    }
    std::string DescribeRegister19ObjectTail() const {
        return Describe(10, 0);
    }
    std::string DescribeStackWords() const {
        return Describe(11, 0);
    }
    std::string DescribeStackReturnSites() const {
        return Describe(12, 0);
    }
    std::string DescribeFaultRegisters() const {
        return Describe(13, 0);
    }
    std::string InstructionClass(std::uint64_t value) const {
        return Describe(14, value);
    }

    std::string DescribeNullReadChain(std::uint64_t return_address) const {
        if (return_address < 8 || read_trace_count_ == 0)
            return "unavailable";
        std::uint32_t branch = 0;
        if (!modules_->ReadCode(return_address - 4, &branch,
                                sizeof(branch)) ||
            (branch & 0xfffffc1fU) != 0xd63f0000U)
            return "not-indirect-link";
        const std::size_t source = (branch >> 5) & 31U;
        std::optional<std::uint64_t> field_offset;
        std::optional<std::size_t> field_base_register;
        for (std::uint64_t distance = 8; distance <= 80; distance += 4) {
            std::uint32_t instruction = 0;
            if (!modules_->ReadCode(return_address - distance, &instruction,
                                    sizeof(instruction)))
                break;
            if ((instruction & 31U) != source) continue;
            if ((instruction & 0xffc00000U) == 0xf9400000U) {
                field_offset =
                    static_cast<std::uint64_t>((instruction >> 10) & 0xfffU) *
                    8U;
                field_base_register =
                    static_cast<std::size_t>((instruction >> 5) & 31U);
            }
            break;
        }
        if (!field_offset) return "producer-not-unsigned-load64";
        const std::size_t newest =
            (read_trace_next_ + read_traces_.size() - 1) %
            read_traces_.size();
        const ReadTrace& producer = read_traces_[newest];
        if (producer.width != sizeof(std::uint64_t) ||
            producer.value != jit_->GetRegister(source) ||
            producer.address < *field_offset)
            return "latest-read-does-not-match-producer";
        const std::uint64_t base = producer.address - *field_offset;
        std::string description =
            std::string("producer-read64-") +
            (producer.value == 0 ? "zero" : "nonzero") + "-pc" +
            HexAddress(producer.program_counter) + "-lr" +
            HexAddress(producer.link_register) + "-sp" +
            HexAddress(producer.stack_pointer) + "-fp" +
            HexAddress(producer.frame_pointer) + "-address" +
            HexAddress(producer.address) + "-base" + HexAddress(base) +
            "-load-target-x" + std::to_string(source) +
            "-load-base-" +
            (*field_base_register == 31
                 ? std::string("sp")
                 : "x" + std::to_string(*field_base_register)) +
            "-from-" +
            DescribeDataAddress(producer.address) + "-offset" +
            std::to_string(*field_offset) + "-target-range-" +
            heap_->DescribeRange(producer.address, sizeof(std::uint64_t)) +
            "-object-range-" +
            heap_->DescribeRange(
                base, static_cast<std::size_t>(*field_offset) +
                          sizeof(std::uint64_t));
        description += DescribeLastWrite(producer.address);
        const std::size_t available =
            std::min(read_trace_count_, read_traces_.size());
        for (std::size_t age = 1; age < available; ++age) {
            const std::size_t index =
                (read_trace_next_ + read_traces_.size() - 1 - age) %
                read_traces_.size();
            const ReadTrace& candidate = read_traces_[index];
            if (candidate.width == sizeof(std::uint64_t) &&
                candidate.value == base) {
                return description + "-base-from-prior-read64-back" +
                       std::to_string(age) + "-prior-address-" +
                       DescribeDataAddress(candidate.address) +
                       "-base-register-" +
                       DescribeLiveRegisterMatch(base);
            }
        }
        return description + "-base-source-not-recent-base-register-" +
               DescribeLiveRegisterMatch(base);
    }

    std::string DescribeLastWrite(std::uint64_t address) const {
        const std::size_t available =
            std::min(write_trace_count_, write_traces_.size());
        for (std::size_t age = 0; age < available; ++age) {
            const std::size_t index =
                (write_trace_next_ + write_traces_.size() - 1 - age) %
                write_traces_.size();
            const WriteTrace& trace = write_traces_[index];
            if (trace.address != address ||
                trace.width != sizeof(std::uint64_t))
                continue;
            std::uint32_t instruction = 0;
            if (!modules_->ReadCode(trace.program_counter, &instruction,
                                    sizeof(instruction)))
                return "-last-write64-code-unreadable";
            if ((instruction & 0xffc00000U) == 0xf9000000U) {
                const std::size_t source = instruction & 31U;
                const std::size_t base = (instruction >> 5) & 31U;
                const std::uint64_t offset =
                    static_cast<std::uint64_t>((instruction >> 10) & 0xfffU) *
                    sizeof(std::uint64_t);
                return "-last-write64-" +
                       std::string(trace.value == 0 ? "zero" : "nonzero") +
                       "-pc" + HexAddress(trace.program_counter) +
                       "-instruction-str-x" + std::to_string(source) +
                       "-base-" +
                       (base == 31 ? std::string("sp")
                                   : "x" + std::to_string(base)) +
                       "-offset" + std::to_string(offset);
            }
            if ((instruction & 0xffe00c00U) == 0xf8000000U) {
                const std::size_t source = instruction & 31U;
                const std::size_t base = (instruction >> 5) & 31U;
                std::int64_t offset =
                    static_cast<std::int64_t>((instruction >> 12) & 0x1ffU);
                if ((offset & 0x100) != 0) offset -= 0x200;
                return "-last-write64-" +
                       std::string(trace.value == 0 ? "zero" : "nonzero") +
                       "-pc" + HexAddress(trace.program_counter) +
                       "-instruction-stur-x" + std::to_string(source) +
                       "-base-" +
                       (base == 31 ? std::string("sp")
                                   : "x" + std::to_string(base)) +
                       "-offset" + std::to_string(offset);
            }
            const std::uint32_t pair_class = instruction & 0xffc00000U;
            if (pair_class == 0xa8000000U ||
                pair_class == 0xa8800000U ||
                pair_class == 0xa9000000U ||
                pair_class == 0xa9800000U) {
                const std::size_t first_source = instruction & 31U;
                const std::size_t base = (instruction >> 5) & 31U;
                const std::size_t second_source =
                    (instruction >> 10) & 31U;
                std::int64_t offset =
                    static_cast<std::int64_t>((instruction >> 15) & 0x7fU);
                if ((offset & 0x40) != 0) offset -= 0x80;
                offset *= static_cast<std::int64_t>(sizeof(std::uint64_t));
                const char* mode =
                    pair_class == 0xa8000000U ? "non-temporal"
                    : pair_class == 0xa8800000U ? "post-index"
                    : pair_class == 0xa9800000U ? "pre-index"
                                                : "offset";
                return "-last-write64-" +
                       std::string(trace.value == 0 ? "zero" : "nonzero") +
                       "-pc" + HexAddress(trace.program_counter) +
                       "-instruction-stp-x" +
                       std::to_string(first_source) + "-x" +
                       std::to_string(second_source) + "-base-" +
                       (base == 31 ? std::string("sp")
                                   : "x" + std::to_string(base)) +
                       "-mode-" + mode + "-offset" +
                       std::to_string(offset);
            }
            if ((instruction & 0xffe00c00U) == 0xf8200800U) {
                const std::size_t source = instruction & 31U;
                const std::size_t base = (instruction >> 5) & 31U;
                const std::size_t offset_register =
                    (instruction >> 16) & 31U;
                return "-last-write64-" +
                       std::string(trace.value == 0 ? "zero" : "nonzero") +
                       "-pc" + HexAddress(trace.program_counter) +
                       "-instruction-str-x" + std::to_string(source) +
                       "-base-" +
                       (base == 31 ? std::string("sp")
                                   : "x" + std::to_string(base)) +
                       "-register-offset-x" +
                       std::to_string(offset_register);
            }
            return "-last-write64-" +
                   std::string(trace.value == 0 ? "zero" : "nonzero") +
                   "-block-pc" + HexAddress(trace.program_counter) +
                   "-instruction-unclassified" +
                   DescribeNearbyZeroStores(trace.program_counter, address);
        }
        return "-last-write64-not-in-current-call";
    }

    std::string DescribeNearbyZeroStores(std::uint64_t block_pc,
                                         std::uint64_t address) const {
        std::string preferred;
        std::string candidates;
        std::size_t candidate_count = 0;
        for (std::int64_t delta = -64; delta <= 128; delta += 4) {
            if (delta < 0 &&
                block_pc < static_cast<std::uint64_t>(-delta))
                continue;
            const std::uint64_t pc =
                delta < 0 ? block_pc - static_cast<std::uint64_t>(-delta)
                          : block_pc + static_cast<std::uint64_t>(delta);
            std::uint32_t instruction = 0;
            if (!modules_->ReadCode(pc, &instruction, sizeof(instruction)))
                continue;
            std::optional<std::uint64_t> inferred_base;
            std::string classification;
            if ((instruction & 0xffc0001fU) == 0xf900001fU) {
                const std::size_t base = (instruction >> 5) & 31U;
                const std::uint64_t offset =
                    static_cast<std::uint64_t>((instruction >> 10) & 0xfffU) *
                    sizeof(std::uint64_t);
                if (address >= offset) inferred_base = address - offset;
                classification = "str-xzr-base-" +
                    (base == 31 ? std::string("sp")
                                : "x" + std::to_string(base)) +
                    "-offset" + std::to_string(offset);
            } else if ((instruction & 0xffe00c1fU) == 0xf800001fU) {
                const std::size_t base = (instruction >> 5) & 31U;
                std::int64_t offset =
                    static_cast<std::int64_t>((instruction >> 12) & 0x1ffU);
                if ((offset & 0x100) != 0) offset -= 0x200;
                if (offset >= 0 &&
                    address >= static_cast<std::uint64_t>(offset))
                    inferred_base =
                        address - static_cast<std::uint64_t>(offset);
                else if (offset < 0 &&
                         address <= std::numeric_limits<std::uint64_t>::max() -
                                        static_cast<std::uint64_t>(-offset))
                    inferred_base =
                        address + static_cast<std::uint64_t>(-offset);
                classification = "stur-xzr-base-" +
                    (base == 31 ? std::string("sp")
                                : "x" + std::to_string(base)) +
                    "-offset" + std::to_string(offset);
            }
            if (classification.empty()) continue;
            ++candidate_count;
            std::string candidate =
                "-candidate" + std::to_string(candidate_count - 1) +
                "-pc" + HexAddress(pc) + "-delta" +
                std::to_string(delta) + "-" + classification;
            if (inferred_base) {
                const std::string range =
                    heap_->DescribeRange(*inferred_base,
                                         sizeof(std::uint64_t));
                candidate += "-inferred-base" +
                             HexAddress(*inferred_base) + "-" + range;
                if (range.find("range-offset0-range-size8") !=
                    std::string::npos)
                    preferred = candidate;
            }
            if (candidate_count <= 8) candidates += candidate;
        }
        return "-nearby-zero-store-count" +
               std::to_string(candidate_count) +
               (preferred.empty() ? "-preferred-none"
                                  : "-preferred" + preferred) +
               candidates;
    }

    std::string DescribeNullBranch(std::uint64_t address) const {
        return Describe(15, address);
    }
    std::string DescribeX0Producer(std::uint64_t address) const {
        return Describe(16, address);
    }

    template <typename T>
    T Read(std::uint64_t address) {
        T value{};
        std::uint64_t watched_generation = 0;
        const bool read = forensic_memory_callbacks_
                              ? ReadMemory(address, &value, sizeof(value),
                                           &watched_generation)
                              : ReadFastMemory(address, &value,
                                               sizeof(value));
        if (!read) {
            std::string import_cell_name;
            if (imports_ != nullptr && address >= imports_->guest_base() &&
                address < imports_->guest_base() + imports_->code_size()) {
                const std::uint64_t cell_index =
                    (address - imports_->guest_base()) / 8;
                const std::optional<std::string_view> resolved =
                    imports_->NameForImmediate(
                        static_cast<std::uint32_t>(cell_index + 1));
                if (resolved.has_value()) {
                    import_cell_name =
                        " import-cell-name=" + std::string(*resolved);
                }
            }
            Abort("guest read touched an invalid range address=" +
                  HexAddress(address) + " size=" +
                  std::to_string(sizeof(T)) + " pc=" +
                  HexAddress(jit_ != nullptr ? jit_->GetPC() : 0) +
                  " pc-module=" +
                  (jit_ != nullptr
                       ? DescribeCodeAddress(jit_->GetPC())
                       : std::string("none")) +
                  " code=" +
                  (jit_ != nullptr
                       ? DescribeCodeWindow(jit_->GetPC())
                       : std::string("unavailable")) +
                  " lr=" +
                  HexAddress(jit_ != nullptr
                                 ? jit_->GetRegister(30)
                                 : 0) +
                  " source=" + DescribeDataAddress(address) +
                  import_cell_name +
                  " register-match=" +
                  (jit_ != nullptr
                       ? DescribeLiveRegisterMatch(address)
                       : std::string("none")) +
                  " registers=" +
                  (jit_ != nullptr ? DescribeGeneralRegisters()
                                   : std::string("none")) +
                  " x19-tail=" +
                  (jit_ != nullptr
                       ? DescribeRegister19ObjectTail()
                       : std::string("unavailable")) +
                  " frame-chain=" +
                  (jit_ != nullptr ? DescribeFrameChain()
                                   : std::string("none")));
        } else {
            if (forensic_memory_callbacks_) {
                CaptureMemoryAccess(Aarch64MemoryCaptureAccess::kRead,
                                    address, &value, sizeof(value),
                                    watched_generation);
                if constexpr (sizeof(T) <= sizeof(std::uint64_t)) {
                    ReadTrace& trace = read_traces_[read_trace_next_];
                    trace.address = address;
                    trace.value = 0;
                    trace.width = sizeof(T);
                    trace.program_counter =
                        jit_ != nullptr ? jit_->GetPC() : 0;
                    trace.link_register =
                        jit_ != nullptr ? jit_->GetRegister(30) : 0;
                    trace.stack_pointer =
                        jit_ != nullptr ? jit_->GetSP() : 0;
                    trace.frame_pointer =
                        jit_ != nullptr ? jit_->GetRegister(29) : 0;
                    std::memcpy(&trace.value, &value, sizeof(T));
                    read_trace_next_ =
                        (read_trace_next_ + 1) % read_traces_.size();
                    if (read_trace_count_ < read_traces_.size())
                        ++read_trace_count_;
                }
            }
            last_read_heap_ = heap_->ContainsAddress(address);
            const std::array<std::uint8_t, sizeof(T)> zero{};
            last_read_zero_ =
                std::memcmp(&value, zero.data(), sizeof(value)) == 0;
        }
        return value;
    }
    template <typename T>
    void Write(std::uint64_t address, T value) {
        std::uint64_t watched_generation = 0;
        const bool written =
            forensic_memory_callbacks_
                ? WriteMemory(address, &value, sizeof(value),
                              &watched_generation)
                : WriteFastMemory(address, &value, sizeof(value));
        if (!written) {
            Abort("guest write touched an invalid range address=" +
                  HexAddress(address) + " size=" +
                  std::to_string(sizeof(T)) + " pc=" +
                  HexAddress(jit_ != nullptr ? jit_->GetPC() : 0) +
                  " pc-module=" +
                  (jit_ != nullptr
                       ? DescribeCodeAddress(jit_->GetPC())
                       : std::string("none")) +
                  " frame-chain=" +
                  (jit_ != nullptr ? DescribeFrameChain()
                                   : std::string("none")) +
                  " return-sites=" +
                  (jit_ != nullptr ? DescribeStackReturnSites()
                                   : std::string("none")) +
                  " regs=" +
                  (jit_ != nullptr ? DescribeFaultRegisters()
                                   : std::string("none")));
        } else if (forensic_memory_callbacks_) {
            CaptureMemoryAccess(Aarch64MemoryCaptureAccess::kWrite, address,
                                &value, sizeof(value), watched_generation);
            if constexpr (sizeof(T) <= sizeof(std::uint64_t)) {
                WriteTrace& trace = write_traces_[write_trace_next_];
                trace = {};
                trace.address = address;
                trace.width = sizeof(T);
                trace.program_counter =
                    jit_ != nullptr ? jit_->GetPC() : 0;
                std::memcpy(&trace.value, &value, sizeof(T));
                write_trace_next_ =
                    (write_trace_next_ + 1) % write_traces_.size();
                if (write_trace_count_ < write_traces_.size())
                    ++write_trace_count_;
            }
        }
    }
    void CaptureMemoryAccess(Aarch64MemoryCaptureAccess access,
                             std::uint64_t address, const void* value,
                             std::size_t size,
                             std::uint64_t watched_generation) {
        if (memory_capture_pending_ || value == nullptr || size == 0 ||
            memory_capture_config_.access != access ||
            memory_capture_config_.watch_generation == 0 ||
            memory_capture_config_.watch_generation != watched_generation)
            return;
        ++memory_capture_match_count_;
        if (memory_capture_match_count_ != memory_capture_config_.occurrence)
            return;
        memory_access_capture_ = {};
        memory_access_capture_.access = access;
        memory_access_capture_.watch_generation = watched_generation;
        memory_access_capture_.occurrence = memory_capture_match_count_;
        memory_access_capture_.address = address;
        memory_access_capture_.size = size;
        std::memcpy(memory_access_capture_.value.data(), value,
                    std::min(size, sizeof(memory_access_capture_.value)));
        memory_capture_pending_ = true;
        if (jit_ != nullptr)
            jit_->HaltExecution(Dynarmic::HaltReason::MemoryAbort);
    }
    template <typename T>
    bool ExclusiveWrite(std::uint64_t address, T value, T expected) {
        T current{};
        if (!ReadMemory(address, &current, sizeof(current)) ||
            current != expected)
            return false;
        if (WriteMemory(address, &value, sizeof(value))) return true;
        Abort("guest exclusive write touched an invalid range");
        return false;
    }
    bool ReadMemory(std::uint64_t address, void* destination,
                    std::size_t size,
                    std::uint64_t* watched_generation = nullptr) const {
        if (watched_generation != nullptr) *watched_generation = 0;
        return armr_cpu_read(heap_->get(), modules_->get(), address, destination,
                             size, nullptr, watched_generation) != 0;
    }
    void TraceCompatibilityAccess(unsigned result, bool write,
                                  std::uint64_t address, std::size_t size) {
        if (result < 4 || compatibility_logs_ >= 12) return;
        ++compatibility_logs_;
        std::fprintf(stderr, "ISOMR_%s address=%llx size=%zu pc=%llx\n",
                     result == 5 ? "DEMAND_ZERO" :
                     write ? "NULL_PAGE_WRITE" : "NULL_PAGE_READ",
                     static_cast<unsigned long long>(address), size,
                     static_cast<unsigned long long>(jit_ ? jit_->GetPC() : 0));
    }
    void ReportHeapCacheStats(const char* direction, const ArmrHeapCachePairStats& stats) const {
        std::fprintf(stderr, "ARMR_HEAP_CACHE_STATS ways=%u direction=%s primary_hits=%llu secondary_hits=%llu capacity_fills=%llu empty_fills=%llu stale_fills=%llu noninstalls=%llu refused=%llu\n",
            static_cast<unsigned>(heap_cache_ways_), direction,
            static_cast<unsigned long long>(stats.primary_hits),
            static_cast<unsigned long long>(stats.secondary_hits),
            static_cast<unsigned long long>(stats.capacity_fills),
            static_cast<unsigned long long>(stats.empty_fills),
            static_cast<unsigned long long>(stats.stale_fills),
            static_cast<unsigned long long>(stats.noninstalls),
            static_cast<unsigned long long>(stats.refused));
    }
    bool ReadFastMemory(std::uint64_t address, void* destination,
                        std::size_t size) {
        std::uint32_t result = 0;
        if (fused_memory_callbacks_) {
            result=armr_cpu_fast_read(module_mapping_.get(),heap_->get(),modules_->get(),address,
                destination,size,&read_access_cache_);
        } else if (module_mapping_ && armr_cpu_mapping_read(module_mapping_.get(),modules_->get(),heap_->get(),address,destination,size)) {
            return true;
        } else if (heap_cache_ways_ != 0) {
            result=armr_cpu_read_pair(heap_->get(),modules_->get(),address,destination,size,
                &read_access_pair_,heap_cache_ways_,report_heap_cache_stats_ ? &read_pair_stats_ : nullptr);
        } else {
            result=armr_cpu_read(heap_->get(),modules_->get(),address,destination,size,&read_access_cache_,nullptr);
        }
        if (full_call_telemetry_active_) {
            if (result == 2) ++last_call_telemetry_.heap_read_cache_hits;
            if (result == 1) ++last_call_telemetry_.heap_read_cache_validations;
        }
        TraceCompatibilityAccess(result, false, address, size);
        return result != 0;
    }
    bool WriteMemory(std::uint64_t address, const void* source,
                     std::size_t size,
                     std::uint64_t* watched_generation = nullptr) {
        if (watched_generation != nullptr) *watched_generation = 0;
        if (forensic_memory_callbacks_ && heap_->ContainsAddress(address)) {
            return heap_->WriteFromGuest(
                address, source, size,
                jit_ != nullptr ? jit_->GetPC() : 0,
                jit_ != nullptr ? jit_->GetRegister(30) : 0,
                thread_pointer_,
                jit_ != nullptr ? jit_->GetSP() : 0,
                imports_->LastDispatchedNameForCurrentThread()
                    .value_or("none"),
                imports_->LastJniDispatchedNameForCurrentThread()
                    .value_or("none"),
                imports_->LastJniSemanticNoteForCurrentThread()
                    .value_or("none"),
                imports_->CurrentDispatchSequenceForCurrentThread()
                    .value_or(0),
                imports_->LastJniDispatchSequenceForCurrentThread()
                    .value_or(0),
                watched_generation);
        }
        return armr_cpu_write(heap_->get(), modules_->get(), address, source,
                              size, nullptr) != 0;
    }
    bool WriteFastMemory(std::uint64_t address, const void* source,
                         std::size_t size) {
        std::uint32_t result = 0;
        if (fused_memory_callbacks_) {
            result=armr_cpu_fast_write(module_mapping_.get(),heap_->get(),modules_->get(),address,
                source,size,&write_access_cache_);
        } else if (module_mapping_ && armr_cpu_mapping_write(module_mapping_.get(),modules_->get(),heap_->get(),address,source,size)) {
            return true;
        } else if (heap_cache_ways_ != 0) {
            result=armr_cpu_write_pair(heap_->get(),modules_->get(),address,source,size,
                &write_access_pair_,heap_cache_ways_,report_heap_cache_stats_ ? &write_pair_stats_ : nullptr);
        } else {
            result=armr_cpu_write(heap_->get(),modules_->get(),address,source,size,&write_access_cache_);
        }
        if (full_call_telemetry_active_) {
            if (result == 2) ++last_call_telemetry_.heap_write_cache_hits;
            if (result == 1) ++last_call_telemetry_.heap_write_cache_validations;
        }
        TraceCompatibilityAccess(result, true, address, size);
        return result != 0;
    }
    void StopOrAbort(std::uint64_t address, const char* failure) {
        if (address != kTerminalAddress ||
            jit_->GetRegister(30) != kTerminalAddress) {
            Abort(failure);
            return;
        }
        stopped_ = true;
        jit_->HaltExecution(Dynarmic::HaltReason::MemoryAbort);
    }
    bool ObserveProcessExitCancellation() {
        if (!process_exit_cancellation_.requested ||
            !process_exit_cancellation_.requested())
            return false;
        if (!process_exit_cancellation_observed_) {
            process_exit_cancellation_observed_ = true;
            process_exit_cancellation_.observed();
        }
        if (jit_ != nullptr)
            jit_->HaltExecution(Dynarmic::HaltReason::MemoryAbort);
        return true;
    }
    void Abort(std::string failure) {
        valid_ = false;
        failure_ = std::move(failure);
        if (jit_ != nullptr)
            jit_->HaltExecution(Dynarmic::HaltReason::MemoryAbort);
    }

    Aarch64ExclusiveMonitor* exclusive_monitor_ = nullptr;
    Elf64ModuleSet* modules_ = nullptr;
    struct PollReturn {
        std::uint64_t lr, sp;
        const ArmrRtRuntime* runtime;
        std::int32_t fd;
        std::uint64_t generation;
    };
    std::vector<PollReturn> frame_returns_;
    const Aarch64ImportRegistry* imports_ = nullptr;
    GuestHeap* heap_ = nullptr;
    std::uint64_t stack_ = 0;
    std::size_t stack_size_ = 0;
    std::uint64_t thread_pointer_ = 0;
    std::uint64_t instruction_budget_ = 0;
    Aarch64MemoryCaptureConfig memory_capture_config_{};
    ArmrBudget budget_{};
    std::uint64_t inter_slice_instruction_budget_ = 0;
    std::uint64_t next_inter_slice_instruction_budget_ = 0;
    Aarch64OwnerThreadInterSliceCallback inter_slice_callback_;
    std::thread::id inter_slice_owner_thread_{};
    bool inter_slice_callback_active_ = false;
    bool inter_slice_renews_total_budget_ = false;
    struct ExecutionBreakpoint {
        std::uint64_t address = 0;
        Aarch64OwnerThreadExecutionBreakpointCallback callback;
    };
    std::vector<ExecutionBreakpoint> execution_breakpoints_;
    std::thread::id execution_breakpoint_owner_thread_{};
    std::uint64_t pending_execution_breakpoint_address_ = 0;
    std::uint32_t terminal_probe_ = 0;
    std::unique_ptr<A64::Jit> jit_;
    std::unique_ptr<Dynarmic::ExclusiveMonitor> owned_monitor_;
    std::optional<std::size_t> processor_id_;
    // Recursive so an owner-thread breakpoint callback (which runs inside
    // CallEntry's locked region) may remove its own breakpoint.
    mutable std::recursive_mutex call_mutex_;
    bool report_import_cost_ = false;
    Aarch64CallTelemetryMode telemetry_mode_ =
        Aarch64CallTelemetryMode::kOff;
    bool call_telemetry_active_ = false;
    bool full_call_telemetry_active_ = false;
    bool svc_category_telemetry_active_ = false;
    bool call_cpu_start_available_ = false;
    std::uint64_t call_cpu_start_ = 0;
    std::uint64_t call_heap_metadata_start_ = 0;
    std::uint64_t call_telemetry_completion_sequence_ = 0;
    std::uint64_t memory_callback_ordinal_ = 0;
    std::chrono::steady_clock::time_point call_wall_start_{};
    Aarch64GuestCallTelemetry last_call_telemetry_{};
    bool valid_ = true;
    bool stopped_ = false;
    bool memory_capture_pending_ = false;
    bool forensic_memory_callbacks_ = false;
    bool fused_memory_callbacks_ = true;
    unsigned compatibility_logs_ = 0;
    std::unique_ptr<ArmrSessionMapping,decltype(&armr_cpu_mapping_destroy)> module_mapping_{
        armr_cpu_mapping_create(),armr_cpu_mapping_destroy};
    ArmrHeapCache read_access_cache_{};
    ArmrHeapCache write_access_cache_{};
    std::uint32_t heap_cache_ways_ = 0;
    bool report_heap_cache_stats_ = false;
    ArmrHeapCachePair read_access_pair_{};
    ArmrHeapCachePair write_access_pair_{};
    ArmrHeapCachePairStats read_pair_stats_{};
    ArmrHeapCachePairStats write_pair_stats_{};
    std::uint64_t memory_capture_match_count_ = 0;
    Aarch64MemoryAccessCapture memory_access_capture_{};
    bool last_read_heap_ = false;
    bool last_read_zero_ = true;
    std::array<ReadTrace, 4096> read_traces_{};
    std::size_t read_trace_count_ = 0;
    std::size_t read_trace_next_ = 0;
    std::array<WriteTrace, 4096> write_traces_{};
    std::size_t write_trace_count_ = 0;
    std::size_t write_trace_next_ = 0;
    std::string failure_;
    std::shared_ptr<WorkerExecutionTelemetry> execution_telemetry_;
    Aarch64GuestProcessExitCancellation process_exit_cancellation_;
    bool process_exit_cancellation_observed_ = false;
};

std::unique_ptr<Aarch64GuestSession> Aarch64GuestSession::Create(
    Elf64ModuleSet* modules, const Aarch64ImportRegistry* imports,
    GuestHeap* heap, std::uint64_t thread_pointer, std::size_t stack_size,
    std::uint64_t instruction_budget, std::string* error,
    Aarch64MemoryCaptureConfig memory_capture,
    std::shared_ptr<WorkerExecutionTelemetry> execution_telemetry,
    Aarch64GuestProcessExitCancellation process_exit_cancellation) {
    return Create(nullptr, modules, imports, heap, thread_pointer,
                  stack_size, instruction_budget, error, memory_capture,
                  std::move(execution_telemetry),
                  std::move(process_exit_cancellation));
}

std::unique_ptr<Aarch64GuestSession> Aarch64GuestSession::Create(
    Aarch64ExclusiveMonitor* exclusive_monitor,
    Elf64ModuleSet* modules, const Aarch64ImportRegistry* imports,
    GuestHeap* heap, std::uint64_t thread_pointer, std::size_t stack_size,
    std::uint64_t instruction_budget, std::string* error,
    Aarch64MemoryCaptureConfig memory_capture,
    std::shared_ptr<WorkerExecutionTelemetry> execution_telemetry,
    Aarch64GuestProcessExitCancellation process_exit_cancellation) {
    if (heap == nullptr || stack_size < 4096) {
        SetError(error, "AArch64 guest stack configuration is invalid");
        return nullptr;
    }
    const std::uint64_t stack = heap->Allocate(stack_size);
    if (stack == 0) {
        SetError(error, "AArch64 guest stack allocation failed: " +
                            heap->DescribeLastAllocationFailure());
        return nullptr;
    }
    auto impl = std::make_unique<Impl>(
        exclusive_monitor, modules, imports, heap, stack, stack_size,
        thread_pointer, instruction_budget, memory_capture,
        std::move(execution_telemetry),
        std::move(process_exit_cancellation));
    if (!impl->Initialize(error)) return nullptr;
    return std::unique_ptr<Aarch64GuestSession>(
        new Aarch64GuestSession(std::move(impl)));
}

Aarch64GuestSession::Aarch64GuestSession(std::unique_ptr<Impl> impl)
    : impl_(std::move(impl)) {}
Aarch64GuestSession::~Aarch64GuestSession() = default;

bool Aarch64GuestSession::Call(
    std::uint64_t function,
    const std::array<std::uint64_t, 8>& arguments, std::uint64_t* result,
    std::string* error) {
    return impl_ != nullptr && impl_->Call(function, arguments, result, error);
}
bool Aarch64GuestSession::CallEntry(
    std::uint64_t function,
    const std::vector<Aarch64CallArgument>& arguments,
    Aarch64CallResult* result, std::string* error) {
    return impl_ != nullptr &&
           impl_->CallEntry(function, arguments, result, error);
}
bool Aarch64GuestSession::SetInstructionBudgetForNextCall(
    std::uint64_t instruction_budget, std::string* error) {
    return impl_ != nullptr &&
           impl_->SetInstructionBudgetForNextCall(instruction_budget, error);
}
bool Aarch64GuestSession::SetOwnerThreadInterSliceCallback(
    std::uint64_t slice_instruction_budget,
    Aarch64OwnerThreadInterSliceCallback callback,
    std::string* error,
    bool renew_total_budget_after_slice) {
    return impl_ != nullptr && impl_->SetOwnerThreadInterSliceCallback(
                                   slice_instruction_budget,
                                   std::move(callback), error,
                                   renew_total_budget_after_slice);
}
void Aarch64GuestSession::ClearOwnerThreadInterSliceCallback() {
    if (impl_ != nullptr) impl_->ClearOwnerThreadInterSliceCallback();
}
bool Aarch64GuestSession::SetOwnerThreadInterSliceBudgetForNextSlice(
    std::uint64_t slice_instruction_budget, std::string* error) {
    return impl_ != nullptr &&
           impl_->SetOwnerThreadInterSliceBudgetForNextSlice(
               slice_instruction_budget, error);
}
bool Aarch64GuestSession::CaptureGuestPcTelemetrySample(
    Aarch64GuestCallTelemetry* telemetry, std::string* error) const {
    return impl_ != nullptr &&
           impl_->CaptureGuestPcTelemetrySample(telemetry, error);
}
bool Aarch64GuestSession::SetOwnerThreadExecutionBreakpoint(
    std::uint64_t guest_address,
    Aarch64OwnerThreadExecutionBreakpointCallback callback,
    std::string* error) {
    return impl_ != nullptr && impl_->SetOwnerThreadExecutionBreakpoint(
                                   guest_address, std::move(callback), error);
}
void Aarch64GuestSession::ClearOwnerThreadExecutionBreakpoint() {
    if (impl_ != nullptr) impl_->ClearOwnerThreadExecutionBreakpoint();
}
bool Aarch64GuestSession::AddOwnerThreadExecutionBreakpoint(
    std::uint64_t guest_address,
    Aarch64OwnerThreadExecutionBreakpointCallback callback,
    std::string* error) {
    return impl_ != nullptr && impl_->AddOwnerThreadExecutionBreakpoint(
                                   guest_address, std::move(callback), error);
}
void Aarch64GuestSession::RemoveOwnerThreadExecutionBreakpoint(
    std::uint64_t guest_address) {
    if (impl_ != nullptr)
        impl_->RemoveOwnerThreadExecutionBreakpoint(guest_address);
}
void Aarch64GuestSession::SetCallTelemetryEnabled(bool enabled) {
    if (impl_ != nullptr) impl_->SetCallTelemetryEnabled(enabled);
}
void Aarch64GuestSession::SetCallTelemetryMode(Aarch64CallTelemetryMode mode) {
    if (impl_ != nullptr) impl_->SetCallTelemetryMode(mode);
}
void Aarch64GuestSession::RequestHalt() {
    if (impl_ != nullptr) impl_->RequestHalt();
}
std::uint64_t Aarch64GuestSession::register_value(std::size_t index) const {
    return impl_ != nullptr ? impl_->RegisterValue(index) : 0;
}
std::uint64_t Aarch64GuestSession::program_counter() const {
    return impl_ != nullptr ? impl_->ProgramCounter() : 0;
}
std::uint64_t Aarch64GuestSession::instructions_executed() const {
    return impl_ != nullptr ? impl_->InstructionsExecuted() : 0;
}
std::uint64_t Aarch64GuestSession::stack_base() const {
    return impl_ != nullptr ? impl_->StackBase() : 0;
}
std::uint64_t Aarch64GuestSession::stack_top() const {
    return impl_ != nullptr ? impl_->StackTop() : 0;
}
std::uint64_t Aarch64GuestSession::stack_pointer() const {
    return impl_ != nullptr ? impl_->StackPointer() : 0;
}
std::uint64_t Aarch64GuestSession::thread_pointer() const {
    return impl_ != nullptr ? impl_->ThreadPointer() : 0;
}
Aarch64MemoryAccessCapture Aarch64GuestSession::memory_access_capture() const {
    return impl_ != nullptr ? impl_->MemoryAccessCapture()
                            : Aarch64MemoryAccessCapture{};
}
Aarch64GuestCallTelemetry Aarch64GuestSession::last_call_telemetry() const {
    return impl_ != nullptr ? impl_->LastCallTelemetry()
                            : Aarch64GuestCallTelemetry{};
}

}  // namespace isomr
