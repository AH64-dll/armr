#include "bionic_thread_state.h"
#include "bionic_threads.h"
#include "bionic_tls.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "guest_thread_stack.h"
#include "import_registry.h"

#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include "host_platform.h"
#ifdef _WIN32
#include <windows.h>
#endif

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <limits>
#include <mutex>
#include <new>
#include <optional>
#include <sstream>
#include <thread>
#include <unordered_map>
#include <utility>
#include <vector>

namespace isomr {
namespace {

bool FinalizeThread(const ArmrWorkers* workers, BionicThreads::GuestCall& executor,
                    std::string* error) {
    std::array<char, 1024> message{};
    if (armr_workers_finalize(workers, &executor, message.data(), message.size()))
        return true;
    if (error) *error = message.data();
    return false;
}

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

#ifdef _WIN32
bool IsExecutableProtection(DWORD protection) {
    const DWORD base = protection & 0xffU;
    return base == PAGE_EXECUTE || base == PAGE_EXECUTE_READ ||
           base == PAGE_EXECUTE_READWRITE || base == PAGE_EXECUTE_WRITECOPY;
}

BionicThreads::WorkerHostResidency ClassifyHostInstructionPointer(
    std::uintptr_t instruction_pointer) {
    MEMORY_BASIC_INFORMATION memory{};
    if (instruction_pointer == 0 ||
        VirtualQuery(reinterpret_cast<LPCVOID>(instruction_pointer), &memory,
                     sizeof(memory)) != sizeof(memory))
        return BionicThreads::WorkerHostResidency::kSampleFailed;
    if (!IsExecutableProtection(memory.Protect))
        return BionicThreads::WorkerHostResidency::kNonExecutable;
    if (memory.Type == MEM_PRIVATE)
        return BionicThreads::WorkerHostResidency::kGeneratedPrivateExecutable;
    if (memory.Type == MEM_IMAGE) {
        const HMODULE main_image = GetModuleHandleW(nullptr);
        return main_image != nullptr && memory.AllocationBase == main_image
                   ? BionicThreads::WorkerHostResidency::kArmrMainImage
                   : BionicThreads::WorkerHostResidency::kOtherImage;
    }
    return BionicThreads::WorkerHostResidency::kNonExecutable;
}

BionicThreads::WorkerHostResidency SampleWorkerHostResidency(
    HANDLE thread_handle, DWORD thread_id) {
    if (thread_handle == nullptr || thread_id == 0)
        return BionicThreads::WorkerHostResidency::kUnavailable;
    if (thread_id == GetCurrentThreadId())
        return BionicThreads::WorkerHostResidency::kSampleFailed;
    if (SuspendThread(thread_handle) == static_cast<DWORD>(-1))
        return BionicThreads::WorkerHostResidency::kSampleFailed;

    CONTEXT context{};
    context.ContextFlags = CONTEXT_CONTROL;
    const bool captured = GetThreadContext(thread_handle, &context) != FALSE;
    const bool resumed = ResumeThread(thread_handle) != static_cast<DWORD>(-1);
    if (!captured || !resumed)
        return BionicThreads::WorkerHostResidency::kSampleFailed;
#if defined(_M_X64)
    return ClassifyHostInstructionPointer(
        static_cast<std::uintptr_t>(context.Rip));
#else
    return BionicThreads::WorkerHostResidency::kSampleFailed;
#endif
}
#else
// Host instruction-pointer sampling of another thread is a Windows-only
// diagnostic for now.
BionicThreads::WorkerHostResidency SampleWorkerHostResidency(
    host::ThreadCpuClock, std::uint64_t) {
    return BionicThreads::WorkerHostResidency::kUnavailable;
}
#endif

}  // namespace

struct BionicThreads::ThreadRecord {
    ThreadRecord(std::uint64_t guest_handle, std::uint64_t worker_ordinal)
        : ThreadRecord(guest_handle, worker_ordinal, worker_ordinal) {}
    ThreadRecord(std::uint64_t guest_handle, std::uint64_t worker_ordinal,
                 std::uint64_t worker_start_group)
        : handle(guest_handle),
          ordinal(worker_ordinal),
          start_group(worker_start_group) {}
    ~ThreadRecord() {
#ifdef _WIN32
        if (cpu_thread_handle != nullptr) (void)CloseHandle(cpu_thread_handle);
#else
        host::CloseThreadCpuClock(cpu_thread_handle);
#endif
    }

    std::uint64_t handle = 0;
    std::uint64_t ordinal = 0;
    const std::uint64_t start_group = 0;
    std::uint64_t start_routine = 0;
    std::uint64_t argument = 0;
    std::uint64_t host_thread_hash = 0;
#ifdef _WIN32
    DWORD host_thread_id = 0;
#else
    std::uint64_t host_thread_id = 0;
#endif
    std::string error;
#ifdef _WIN32
    HANDLE cpu_thread_handle = nullptr;
#else
    host::ThreadCpuClock cpu_thread_handle;
    std::optional<std::uint64_t> final_cpu_100ns;
#endif
    std::uint64_t execution_slice_ticks = 0;
    std::shared_ptr<WorkerExecutionTelemetry> execution_telemetry;
    std::shared_ptr<std::atomic<bool>> process_exit_cancellation_requested =
        std::make_shared<std::atomic<bool>>(false);
    std::shared_ptr<std::atomic<bool>> process_exit_cancellation_observed =
        std::make_shared<std::atomic<bool>>(false);
    std::mutex mutex;
    bool completed = false;
    bool execution_ok = false;
    bool detached = false;
    bool join_claimed = false;
};

struct BionicThreads::SharedState {
    struct WorkerStartGroup {
        std::uint64_t start_routine = 0;
        std::uint64_t first_ordinal = 0;
    };
    const ArmrWorkers* workers = nullptr;
    GuestHeap* heap = nullptr;
    GuestAddressSpace* address_space = nullptr;
    BionicThreadState* thread_state = nullptr;
    BionicTls* tls = nullptr;
    GuestExecutorFactory executor_factory;
    ThreadHook attach_hook;
    ThreadHook detach_hook;
    mutable std::mutex mutex;
    std::unordered_map<std::uint64_t, std::shared_ptr<ThreadRecord>> threads;
    std::uint64_t next_worker_ordinal = 0;
    // Raw routines remain internal equality keys. Representatives survive
    // record cleanup for the lifetime of this BionicThreads instance.
    std::vector<WorkerStartGroup> worker_start_groups;
    bool worker_creation_started = false;
    std::atomic<bool> worker_cpu_sampling_enabled{false};
    bool worker_execution_sampling_enabled = false;
    bool worker_execution_sampling_configured = false;
    std::atomic<bool> process_exit_requested{false};
    std::atomic<int> process_exit_code{0};
    std::uint64_t worker_execution_slice_ticks = 0;
    std::vector<std::uint64_t> worker_pc_groups;
    std::string first_completed_worker_failure;
};

BionicThreads::BionicThreads(GuestHeap* heap, GuestAddressSpace* address_space,
                             BionicThreadState* thread_state, BionicTls* tls,
                             GuestExecutorFactory executor_factory,
                             ThreadHook attach_hook, ThreadHook detach_hook)
    : shared_(std::make_shared<SharedState>()),
      host_(heap, address_space, thread_state, nullptr,
            tls ? tls->get() : nullptr) {
    shared_->heap = heap;
    shared_->address_space = address_space;
    shared_->thread_state = thread_state;
    shared_->tls = tls;
    shared_->executor_factory = std::move(executor_factory);
    shared_->attach_hook = std::move(attach_hook);
    shared_->detach_hook = std::move(detach_hook);
    host_.set_process(nullptr, this);
    ArmrWorkerHooks hooks{};
    hooks.context = shared_.get();
    hooks.host = host_.get();
    hooks.prepare = Prepare;
    hooks.mark = Mark;
    hooks.execute = [](void* ctx, std::uint64_t handle, std::uint64_t* value) {
        auto* shared = static_cast<SharedState*>(ctx);
        std::shared_ptr<ThreadRecord> record;
        {
            const std::lock_guard lock(shared->mutex);
            record = shared->threads.at(handle);
        }
        try {
            return WorkerMain(shared, record, value);
        } catch (...) {
            const std::lock_guard lock(shared->mutex);
            shared->first_completed_worker_failure =
                "guest worker callback threw an exception";
            return 0;
        }
    };
    hooks.open = [](void* ctx) -> void* {
        auto* shared = static_cast<SharedState*>(ctx);
        try {
            if (!shared->thread_state || !shared->executor_factory)
                return nullptr;
            auto id = shared->thread_state->CurrentErrnoAddress();
            if (!id) return nullptr;
            std::string error;
            auto executor = shared->executor_factory(*id, &error);
            return executor ? new GuestCall(std::move(executor)) : nullptr;
        } catch (...) {
            return nullptr;
        }
    };
    hooks.invoke = [](void* session, std::uint64_t f, std::uint64_t a,
                      std::uint64_t b, std::uint64_t* out, char* message,
                      std::size_t n) {
        try {
            std::string error;
            if ((*static_cast<GuestCall*>(session))(f, {a, b}, out, &error))
                return 1;
            std::snprintf(message, n, "%s",
                          error.empty() ? "guest call failed" : error.c_str());
        } catch (...) {
            std::snprintf(message, n, "guest call threw an exception");
        }
        return 0;
    };
    hooks.close = [](void* session) {
        delete static_cast<GuestCall*>(session);
    };
    workers_ = armr_workers_create(hooks);
    if (!workers_) throw std::bad_alloc();
    shared_->workers = workers_;
}
BionicThreads::~BionicThreads() { armr_workers_destroy(workers_); }

// Keep only native session and sampling data here. Rust publishes the
// guest handle and owns the OS worker, join rights and storage lifetime.
std::uint64_t BionicThreads::Prepare(void* ctx, std::uint64_t handle,
                                     std::uint64_t start, std::uint64_t arg,
                                     int detached) {
    auto* shared = static_cast<SharedState*>(ctx);
    if (!shared->thread_state || !shared->tls || !shared->executor_factory)
        return 22;
    try {
        const std::lock_guard lock(shared->mutex);
        shared->worker_creation_started = true;
        const auto ordinal = shared->next_worker_ordinal++;
        std::shared_ptr<ThreadRecord> record;
        if (!shared->worker_cpu_sampling_enabled.load(
                std::memory_order_acquire)) {
            record = std::make_shared<ThreadRecord>(handle, ordinal);
        } else {
            auto group = ordinal;
            for (const auto& entry : shared->worker_start_groups) {
                if (entry.start_routine == start) {
                    group = entry.first_ordinal;
                    break;
                }
            }
            record = std::make_shared<ThreadRecord>(handle, ordinal, group);
            if (shared->worker_execution_sampling_enabled && ordinal < 2) {
                record->execution_slice_ticks =
                    shared->worker_execution_slice_ticks;
                record->execution_telemetry =
                    std::make_shared<WorkerExecutionTelemetry>();
            }
            if (group == ordinal)
                shared->worker_start_groups.push_back({start, ordinal});
        }
        record->start_routine = start;
        record->argument = arg;
        record->detached = detached != 0;
        shared->threads.emplace(handle, record);
        return 0;
    } catch (...) {
        return 11;
    }
}
void BionicThreads::Mark(void* ctx, std::uint64_t handle, std::uint32_t op) {
    auto* shared = static_cast<SharedState*>(ctx);
    const std::lock_guard lock(shared->mutex);
    if (op == 3) {
        for (const auto& entry : shared->threads)
            entry.second->process_exit_cancellation_requested->store(
                true, std::memory_order_release);
    } else if (op == 0) {
        shared->threads.erase(handle);
    } else {
        auto& record = shared->threads.at(handle);
        const std::lock_guard record_lock(record->mutex);
        record->detached = op == 1;
        record->join_claimed = op == 2;
    }
}
int BionicThreads::WorkerMain(SharedState* shared,
                              const std::shared_ptr<ThreadRecord>& record,
                              std::uint64_t* output) {
    {
        const std::lock_guard lock(record->mutex);
        record->host_thread_hash = static_cast<std::uint64_t>(
            std::hash<std::thread::id>{}(std::this_thread::get_id()));
        record->host_thread_id = static_cast<decltype(record->host_thread_id)>(
            host::CurrentThreadId());
    }
    const bool capture_host_handle =
        shared->worker_cpu_sampling_enabled.load(std::memory_order_acquire) ||
        [] { return host::EnvFlag("ISOMR_THREAD_SAMPLE"); }();
    if (capture_host_handle) {
#ifdef _WIN32
        HANDLE cpu_thread_handle = nullptr;
        (void)DuplicateHandle(GetCurrentProcess(), GetCurrentThread(),
                              GetCurrentProcess(), &cpu_thread_handle, 0, FALSE,
                              DUPLICATE_SAME_ACCESS);
#else
        const host::ThreadCpuClock cpu_thread_handle =
            host::OpenCurrentThreadCpuClock();
#endif
        const std::lock_guard lock(record->mutex);
        record->cpu_thread_handle = cpu_thread_handle;
    }
    std::string error;
    bool ok =
        shared->thread_state != nullptr && shared->tls != nullptr &&
        shared->executor_factory &&
        shared->thread_state->AttachCurrentThreadAt(record->handle, &error);
    bool hook_attached = false;
    if (ok && shared->attach_hook) {
        ok = shared->attach_hook(&error);
        hook_attached = ok;
    }
    GuestCall executor;
    if (ok) {
        GuestExecutorContext context;
        context.thread_handle = record->handle;
        context.ordinal = record->ordinal;
        context.start_group = record->start_group;
        context.execution_slice_ticks = record->execution_slice_ticks;
        context.worker_execution = true;
        context.execution_telemetry = record->execution_telemetry;
        context.process_exit_cancellation_requested =
            [requested = record->process_exit_cancellation_requested] {
                return requested->load(std::memory_order_acquire);
            };
        context.process_exit_cancellation_observed =
            [observed = record->process_exit_cancellation_observed] {
                observed->store(true, std::memory_order_release);
            };
        executor = shared->executor_factory(std::move(context), &error);
        ok = static_cast<bool>(executor);
    }
    std::uint64_t result = 0;
    std::array<std::uint64_t, 8> arguments{};
    arguments[0] = record->argument;
    if (ok) {
        std::uint64_t ctx_head = 0;
        if (shared->address_space != nullptr && record->argument != 0) {
            (void)shared->address_space->Read(record->argument, &ctx_head,
                                              sizeof(ctx_head));
        }
        std::fprintf(
            stdout,
            "ISOMR_CTR_THREAD_BEGIN start=0x%llx arg=0x%llx head=0x%llx "
            "tid=%u\n",
            (unsigned long long)record->start_routine,
            (unsigned long long)record->argument, (unsigned long long)ctx_head,
            static_cast<unsigned>(
                std::hash<std::thread::id>{}(std::this_thread::get_id())));
        ok = executor(record->start_routine, arguments, &result, &error);
        if (!ok && shared->address_space != nullptr && record->argument != 0) {
            (void)shared->address_space->Read(record->argument, &ctx_head,
                                              sizeof(ctx_head));
            std::fprintf(stdout, "ISOMR_CTR_THREAD_END ctx-head=0x%llx\n",
                         (unsigned long long)ctx_head);
        }
        std::fprintf(stdout,
                     "ISOMR_CTR_THREAD_END start=0x%llx ok=%d error=%s\n",
                     (unsigned long long)record->start_routine, ok ? 1 : 0,
                     error.c_str());
    }

    bool process_exit_cancelled = false;
    const auto accept_process_exit_cancellation = [&] {
        if (!ok && record->process_exit_cancellation_observed->load(
                       std::memory_order_acquire)) {
            process_exit_cancelled = true;
            ok = true;
            error.clear();
        }
    };
    accept_process_exit_cancellation();

    if (ok && !process_exit_cancelled)
        ok = FinalizeThread(shared->workers, executor, &error);
    accept_process_exit_cancellation();

    if (shared->tls != nullptr &&
        !shared->tls->ClearCurrentThreadValues(&error))
        ok = false;
    if (hook_attached && shared->detach_hook && !shared->detach_hook(&error))
        ok = false;
    if (shared->thread_state != nullptr &&
        !shared->thread_state->DetachCurrentThread(false, &error))
        ok = false;
    executor = {};

    std::string published_failure;
    if (!ok) {
        std::ostringstream message;
        message << "guest worker handle=0x" << std::hex << record->handle
                << " start=0x" << record->start_routine << std::dec
                << " failed: "
                << (error.empty() ? "unspecified execution failure" : error);
        published_failure = message.str();
    }
    *output = result;
    {
        const std::lock_guard lock(record->mutex);
        record->execution_ok = ok;
        record->error = std::move(error);
#ifndef _WIN32
        // A POSIX CPU clock expires with its thread. Capture the final
        // reading before publishing completion, even for joinable workers.
        std::uint64_t kernel = 0;
        std::uint64_t user = 0;
        if (capture_host_handle &&
            host::ReadThreadCpuTime100ns(record->cpu_thread_handle, &kernel,
                                         &user))
            record->final_cpu_100ns = kernel + user;
#endif
        record->completed = true;
    }
    {
        const std::lock_guard lock(shared->mutex);
        if (!published_failure.empty() &&
            shared->first_completed_worker_failure.empty()) {
            shared->first_completed_worker_failure =
                std::move(published_failure);
        }
    }
    return process_exit_cancelled ? 2 : (ok ? 1 : 0);
}

bool BionicThreads::ConfigureQsortOperationTelemetry(
    QsortOperationTelemetryMode mode, std::string*) {
    return armr_workers_call(workers_, ARMR_SORT_MODE,
                             static_cast<unsigned>(mode), 0, 0, 0) == 0;
}
bool BionicThreads::ConfigureQsortAlgorithm(QsortAlgorithm algorithm,
                                            std::string*) {
    return armr_workers_call(workers_, ARMR_SORT_ALGORITHM,
                             static_cast<unsigned>(algorithm), 0, 0, 0) == 0;
}
bool BionicThreads::TakeQsortOperationSnapshot(
    QsortOperationSnapshot* out) const {
    return out && armr_workers_snapshot(workers_, out) != 0;
}
int BionicThreads::Create(std::uint64_t out, std::uint64_t attr,
                          std::uint64_t start, std::uint64_t arg) {
    return static_cast<int>(
        armr_workers_call(workers_, ARMR_WORKER_CREATE, out, attr, start, arg));
}
int BionicThreads::Join(std::uint64_t id, std::uint64_t out) {
    return static_cast<int>(
        armr_workers_call(workers_, ARMR_WORKER_JOIN, id, out, 0, 0));
}
int BionicThreads::Detach(std::uint64_t id) {
    return static_cast<int>(
        armr_workers_call(workers_, ARMR_WORKER_DETACH, id, 0, 0, 0));
}
std::size_t BionicThreads::thread_count() const {
    return armr_workers_call(workers_, ARMR_WORKER_COUNT, 0, 0, 0, 0);
}
std::size_t BionicThreads::active_count() const {
    return armr_workers_call(workers_, ARMR_WORKER_ACTIVE, 0, 0, 0, 0);
}

bool BionicThreads::CancelAndReapWorkersForProcessExit(
    ProcessExitWakeBlockedCalls wake_blocked_calls,
    std::chrono::milliseconds timeout, ProcessExitWorkerCleanup* cleanup,
    std::string* error) {
    if (!wake_blocked_calls || cleanup == nullptr ||
        timeout < std::chrono::milliseconds::zero()) {
        SetError(error, "process-exit worker cleanup arguments are invalid");
        return false;
    }
    *cleanup = {};
    cleanup->cancellation_requests =
        armr_workers_call(workers_, ARMR_WORKER_EXIT, 0, 0, 0, 0);
    if (cleanup->cancellation_requests ==
        std::numeric_limits<std::size_t>::max()) {
        SetError(error, "process-exit worker cleanup already started");
        return false;
    }
    try {
        cleanup->blocked_calls_woken = wake_blocked_calls();
    } catch (...) {
        SetError(error, "process-exit blocked-call wake threw an exception");
        return false;
    }

    if (!armr_workers_reap(
            workers_, static_cast<std::uint64_t>(timeout.count()),
            &cleanup->cancellation_observed, &cleanup->workers_reaped)) {
        SetError(error, "process-exit worker cancellation timed out: " +
                            DescribeThreads());
        return false;
    }
    return true;
}
void BionicThreads::RequestProcessExit(int exit_code) noexcept {
    shared_->process_exit_code.store(exit_code, std::memory_order_relaxed);
    shared_->process_exit_requested.store(true, std::memory_order_release);
    const std::lock_guard lock(shared_->mutex);
    for (const auto& [handle, record] : shared_->threads) {
        (void)handle;
        if (record != nullptr)
            record->process_exit_cancellation_requested->store(
                true, std::memory_order_release);
    }
}

bool BionicThreads::process_exit_requested() const noexcept {
    return shared_->process_exit_requested.load(std::memory_order_acquire);
}

int BionicThreads::process_exit_code() const noexcept {
    return shared_->process_exit_code.load(std::memory_order_relaxed);
}

bool BionicThreads::CheckCompletedWorkerFailure(std::string* error) const {
    const std::lock_guard lock(shared_->mutex);
    if (shared_->first_completed_worker_failure.empty()) return true;
    SetError(error, shared_->first_completed_worker_failure);
    return false;
}

bool BionicThreads::AcknowledgeCompletedWorkerFailure(std::string* error) {
    const std::lock_guard lock(shared_->mutex);
    if (shared_->first_completed_worker_failure.empty()) return false;
    if (error != nullptr) *error = shared_->first_completed_worker_failure;
    shared_->first_completed_worker_failure.clear();
    return true;
}

bool BionicThreads::RunManagedGuestLoop(ManagedGuestLoop loop,
                                        std::string* error) {
    if (!loop || shared_->heap == nullptr || shared_->thread_state == nullptr ||
        shared_->tls == nullptr || !shared_->executor_factory) {
        SetError(error, "managed guest loop configuration is invalid");
        return false;
    }
    const std::uint64_t handle =
        shared_->heap->Callocate(1, BionicThreadState::kStorageSize);
    if (handle == 0) {
        SetError(error, "managed guest loop thread-state allocation failed");
        return false;
    }

    bool ok = shared_->thread_state->AttachCurrentThreadAt(handle, error);
    bool hook_attached = false;
    if (ok && shared_->attach_hook) {
        ok = shared_->attach_hook(error);
        hook_attached = ok;
    }
    GuestCall executor;
    if (ok) {
        executor =
            shared_->executor_factory(GuestExecutorContext{handle}, error);
        ok = static_cast<bool>(executor);
    }
    if (ok) ok = loop(executor, error);

    if (ok) ok = FinalizeThread(workers_, executor, error);

    if (!shared_->tls->ClearCurrentThreadValues(error)) ok = false;
    if (hook_attached && shared_->detach_hook && !shared_->detach_hook(error))
        ok = false;
    if (!shared_->thread_state->DetachCurrentThread(false, error)) ok = false;
    executor = {};
    std::string release_error;
    if (!shared_->heap->Release(handle, &release_error)) {
        if (ok) SetError(error, std::move(release_error));
        ok = false;
    }

    if (!ok) {
        std::string message = "managed guest loop failed: ";
        message += error != nullptr && !error->empty()
                       ? *error
                       : "unspecified execution failure";
        const std::lock_guard lock(shared_->mutex);
        if (shared_->first_completed_worker_failure.empty())
            shared_->first_completed_worker_failure = std::move(message);
    }
    return ok;
}

std::string BionicThreads::DescribeThreads() const {
    std::vector<std::shared_ptr<ThreadRecord>> records;
    {
        const std::lock_guard lock(shared_->mutex);
        records.reserve(shared_->threads.size());
        for (const auto& entry : shared_->threads)
            records.push_back(entry.second);
    }
    std::sort(records.begin(), records.end(),
              [](const std::shared_ptr<ThreadRecord>& left,
                 const std::shared_ptr<ThreadRecord>& right) {
                  return left->handle < right->handle;
              });
    std::ostringstream description;
    description << "count" << records.size();
    for (const std::shared_ptr<ThreadRecord>& record : records) {
        const std::lock_guard lock(record->mutex);
        description << "|handle0x" << std::hex << record->handle << "-start0x"
                    << record->start_routine << "-host0x"
                    << record->host_thread_hash << std::dec << "-state"
                    << (record->completed ? "complete" : "active")
                    << "-execution";
        if (!record->completed) {
            description << "pending";
        } else {
            description << (record->execution_ok ? "pass" : "fail");
        }
        description << "-detached" << (record->detached ? 1 : 0) << "-join"
                    << (record->join_claimed ? 1 : 0);
        if (!record->completed) {
            const BionicThreads::WorkerHostResidency residency =
                SampleWorkerHostResidency(record->cpu_thread_handle,
                                          record->host_thread_id);
            const char* residency_name = "unavailable";
            switch (residency) {
                case BionicThreads::WorkerHostResidency::
                    kGeneratedPrivateExecutable:
                    residency_name = "jit";
                    break;
                case BionicThreads::WorkerHostResidency::kArmrMainImage:
                    residency_name = "host";
                    break;
                case BionicThreads::WorkerHostResidency::kOtherImage:
                    residency_name = "other";
                    break;
                case BionicThreads::WorkerHostResidency::kNonExecutable:
                    residency_name = "nonexec";
                    break;
                case BionicThreads::WorkerHostResidency::kSampleFailed:
                    residency_name = "samplefail";
                    break;
                case BionicThreads::WorkerHostResidency::kUnavailable:
                default:
                    break;
            }
            description << "-residency" << residency_name;
        }
        if (record->completed && !record->execution_ok) {
            std::string failure = record->error.substr(0, 512);
            for (char& character : failure) {
                if (character == '|' || character == '\r' || character == '\n')
                    character = '_';
            }
            description << "-error"
                        << (failure.empty() ? "unspecified" : failure);
            if (record->error.size() > failure.size())
                description << "-truncated1";
        }
    }
    return description.str();
}

bool BionicThreads::ConfigureWorkerCpuSampling(WorkerCpuSamplingMode mode,
                                               std::string* error) {
    const std::lock_guard lock(shared_->mutex);
    if (shared_->worker_creation_started) {
        SetError(
            error,
            "worker CPU sampling must be configured before worker creation");
        return false;
    }
    shared_->worker_cpu_sampling_enabled.store(
        mode == WorkerCpuSamplingMode::kEnabled, std::memory_order_release);
    return true;
}

bool BionicThreads::TakeWorkerCpuSnapshot(WorkerCpuSnapshot* snapshot) const {
    if (snapshot == nullptr ||
        !shared_->worker_cpu_sampling_enabled.load(std::memory_order_acquire))
        return false;

    std::array<std::shared_ptr<ThreadRecord>, kMaxWorkerCpuSnapshotRecords>
        selected{};
    std::size_t selected_count = 0;
    std::size_t total = 0;
    {
        const std::lock_guard lock(shared_->mutex);
        total = shared_->threads.size();
        for (const auto& entry : shared_->threads) {
            const std::shared_ptr<ThreadRecord>& candidate = entry.second;
            std::size_t position = selected_count;
            if (position == selected.size()) {
                if (candidate->ordinal >= selected[position - 1]->ordinal)
                    continue;
                --position;
            } else {
                ++selected_count;
            }
            while (position != 0 &&
                   candidate->ordinal < selected[position - 1]->ordinal) {
                if (position < selected.size())
                    selected[position] = selected[position - 1];
                --position;
            }
            selected[position] = candidate;
        }
    }

    WorkerCpuSnapshot result;
    result.total = total;
    result.sampled = selected_count;
    result.dropped = total - selected_count;
    result.records.reserve(selected_count);
    for (std::size_t index = 0; index < selected_count; ++index) {
        const std::shared_ptr<ThreadRecord>& record = selected[index];
        WorkerCpuRecord sample;
        sample.ordinal = record->ordinal;
        {
            const std::lock_guard lock(record->mutex);
            sample.start_group = record->start_group;
            sample.lifecycle = record->completed
                                   ? WorkerLifecycleState::kCompleted
                                   : WorkerLifecycleState::kActive;
#ifndef _WIN32
            std::uint64_t kernel_100ns = 0;
            std::uint64_t user_100ns = 0;
            if (record->completed) {
                sample.cpu_available = record->final_cpu_100ns.has_value();
                sample.cpu_100ns = record->final_cpu_100ns.value_or(0);
            } else if (host::ReadThreadCpuTime100ns(
                           record->cpu_thread_handle, &kernel_100ns,
                           &user_100ns)) {
                sample.cpu_available = true;
                sample.cpu_100ns = kernel_100ns + user_100ns;
            }
#else
            FILETIME creation{};
            FILETIME exit{};
            FILETIME kernel{};
            FILETIME user{};
            if (record->cpu_thread_handle != nullptr &&
                GetThreadTimes(record->cpu_thread_handle, &creation, &exit,
                               &kernel, &user)) {
                ULARGE_INTEGER kernel_units{};
                kernel_units.LowPart = kernel.dwLowDateTime;
                kernel_units.HighPart = kernel.dwHighDateTime;
                ULARGE_INTEGER user_units{};
                user_units.LowPart = user.dwLowDateTime;
                user_units.HighPart = user.dwHighDateTime;
                sample.cpu_available = true;
                sample.cpu_100ns =
                    kernel_units.QuadPart >
                            (std::numeric_limits<std::uint64_t>::max)() -
                                user_units.QuadPart
                        ? (std::numeric_limits<std::uint64_t>::max)()
                        : kernel_units.QuadPart + user_units.QuadPart;
            }
#endif
        }
        result.records.push_back(sample);
    }
    *snapshot = std::move(result);
    return true;
}

bool BionicThreads::ConfigureWorkerExecutionSampling(
    WorkerExecutionSamplingMode mode,
    const std::vector<std::uint64_t>& ordinals, std::uint64_t slice_ticks,
    std::string* error) {
    const std::lock_guard lock(shared_->mutex);
    if (shared_->worker_creation_started) {
        SetError(error,
                 "worker execution sampling must be configured before worker "
                 "creation");
        return false;
    }
    if (shared_->worker_execution_sampling_configured) {
        SetError(error, "worker execution sampling is already configured");
        return false;
    }
    const bool enabled = mode == WorkerExecutionSamplingMode::kEnabled;
    if (enabled &&
        !shared_->worker_cpu_sampling_enabled.load(std::memory_order_acquire)) {
        SetError(error,
                 "worker execution sampling requires worker CPU sampling");
        return false;
    }
    if (enabled &&
        (ordinals.size() != 2 || ordinals[0] != 0 || ordinals[1] != 1)) {
        SetError(error,
                 "worker execution sampling selector must be ordinals:0,1");
        return false;
    }
    if (!enabled && !ordinals.empty()) {
        SetError(error, "disabled worker execution sampling has a selector");
        return false;
    }
    if (!enabled && slice_ticks != 0) {
        SetError(error, "disabled worker execution sampling has slice ticks");
        return false;
    }
    shared_->worker_execution_sampling_enabled = enabled;
    shared_->worker_execution_slice_ticks = slice_ticks;
    shared_->worker_execution_sampling_configured = true;
    return true;
}

bool BionicThreads::TakeWorkerExecutionSnapshot(
    WorkerExecutionSnapshot* snapshot) const {
    if (snapshot == nullptr) return false;
    std::array<std::pair<std::uint64_t, std::shared_ptr<ThreadRecord>>, 2>
        selected{};
    std::size_t count = 0;
    {
        const std::lock_guard lock(shared_->mutex);
        if (!shared_->worker_execution_sampling_enabled) return false;
        for (const auto& entry : shared_->threads) {
            if (entry.second->execution_telemetry && count < selected.size())
                selected[count++] = {entry.second->ordinal, entry.second};
        }
    }
    if (count == 2 && selected[1].first < selected[0].first)
        std::swap(selected[0], selected[1]);
    WorkerExecutionSnapshot result;
    result.records.reserve(count);
    for (std::size_t index = 0; index < count; ++index) {
        const auto& record = selected[index].second;
        WorkerExecutionTelemetrySnapshot internal;
        if (!record->execution_telemetry->TakeSnapshot(&internal)) continue;
        WorkerExecutionRecord output;
        output.ordinal = record->ordinal;
        output.start_group = record->start_group;
        output.phase = internal.phase;
        output.sample_sequence = internal.sample_sequence;
        decltype(record->cpu_thread_handle) host_thread_handle{};
        decltype(record->host_thread_id) host_thread_id = 0;
        bool completed = false;
        {
            const std::lock_guard lock(record->mutex);
            host_thread_handle = record->cpu_thread_handle;
            host_thread_id = record->host_thread_id;
            completed = record->completed;
        }
        if (!completed) {
            output.host_residency =
                SampleWorkerHostResidency(host_thread_handle, host_thread_id);
        }
        if (internal.pc_valid) {
            const std::lock_guard lock(shared_->mutex);
            const auto found =
                std::find(shared_->worker_pc_groups.begin(),
                          shared_->worker_pc_groups.end(), internal.raw_pc);
            if (found != shared_->worker_pc_groups.end()) {
                output.pc_group_state = WorkerPcGroupState::kAvailable;
                output.pc_group = static_cast<std::uint64_t>(
                    found - shared_->worker_pc_groups.begin());
            } else if (shared_->worker_pc_groups.size() < kMaxWorkerPcGroups) {
                output.pc_group_state = WorkerPcGroupState::kAvailable;
                output.pc_group = shared_->worker_pc_groups.size();
                shared_->worker_pc_groups.push_back(internal.raw_pc);
            } else {
                output.pc_group_state = WorkerPcGroupState::kOverflow;
            }
        }
        result.records.push_back(output);
    }
    *snapshot = std::move(result);
    return true;
}

bool BionicThreads::ResolveWorkerExecutionGuestPcLocalOnly(
    const WorkerExecutionRecord& record, std::uint64_t* guest_pc) const {
    if (guest_pc == nullptr ||
        record.pc_group_state != WorkerPcGroupState::kAvailable)
        return false;
    const std::lock_guard lock(shared_->mutex);
    if (!shared_->worker_execution_sampling_enabled ||
        record.pc_group >= shared_->worker_pc_groups.size())
        return false;
    *guest_pc = shared_->worker_pc_groups[record.pc_group];
    return true;
}

}  // namespace isomr
