// Host waitable timers and injected test callbacks. Guest behavior lives in Rust.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif
#include "host_platform.h"
#ifdef _WIN32
#include <windows.h>
#else
#include <cerrno>
#include <new>
#include <time.h>
#endif

#include "bionic_time.h"

#include "bionic_thread_state.h"
#include "guest_address_space.h"
#include "guest_heap.h"
#include "import_registry.h"

#include <cstdint>
#include <chrono>
#include <ctime>
#include <cstdio>
#include <limits>
#include <thread>
#include <utility>

namespace isomr {
namespace {
constexpr std::uint64_t kNanosecondsPerTick = 100ULL;
#ifndef _WIN32
// Linux has no waitable-timer object; a heap deadline plus an absolute
// clock_nanosleep gives the same one-shot high-resolution sleep.
constexpr std::uint32_t ERROR_SUCCESS = 0;
constexpr std::uint32_t ERROR_INVALID_FUNCTION = 1;
constexpr std::uint32_t ERROR_UNHANDLED_EXCEPTION = 574;

BionicWaitableTimerApi NativeWaitableTimerApi() {
    BionicWaitableTimerApi api;
    api.create_high_resolution = []() {
        auto* deadline = new (std::nothrow) timespec{};
        return BionicWaitableTimerCreateResult{
            deadline, deadline == nullptr ? std::uint32_t{ENOMEM}
                                          : ERROR_SUCCESS};
    };
    api.set_relative_100ns = [](void* handle, std::int64_t due_time) {
        // Windows convention: negative due time is relative, in 100 ns.
        if (handle == nullptr || due_time > 0)
            return BionicWaitableTimerResult{false, EINVAL};
        timespec now{};
        clock_gettime(CLOCK_MONOTONIC, &now);
        const std::uint64_t relative_ns =
            static_cast<std::uint64_t>(-due_time) * 100ULL;
        std::uint64_t ns = static_cast<std::uint64_t>(now.tv_nsec) +
                           relative_ns % 1000000000ULL;
        auto* deadline = static_cast<timespec*>(handle);
        deadline->tv_sec = now.tv_sec +
                           static_cast<time_t>(relative_ns / 1000000000ULL) +
                           static_cast<time_t>(ns / 1000000000ULL);
        deadline->tv_nsec = static_cast<long>(ns % 1000000000ULL);
        return BionicWaitableTimerResult{true, ERROR_SUCCESS};
    };
    api.wait = [](void* handle) {
        if (handle == nullptr) return BionicWaitableTimerResult{false, EINVAL};
        const auto* deadline = static_cast<const timespec*>(handle);
        int rc = 0;
        while ((rc = clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME, deadline,
                                     nullptr)) == EINTR) {
        }
        return BionicWaitableTimerResult{rc == 0,
                                         static_cast<std::uint32_t>(rc)};
    };
    api.close = [](void* handle) {
        delete static_cast<timespec*>(handle);
        return BionicWaitableTimerResult{true, ERROR_SUCCESS};
    };
    return api;
}
#else
BionicWaitableTimerApi NativeWaitableTimerApi() {
    BionicWaitableTimerApi api;
    api.create_high_resolution = []() {
        HANDLE handle = CreateWaitableTimerExW(
            nullptr, nullptr, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_MODIFY_STATE | SYNCHRONIZE);
        return BionicWaitableTimerCreateResult{
            handle, handle == nullptr ? GetLastError() : ERROR_SUCCESS};
    };
    api.set_relative_100ns = [](void* handle, std::int64_t due_time) {
        LARGE_INTEGER due{};
        due.QuadPart = due_time;
        const BOOL succeeded = SetWaitableTimerEx(
            static_cast<HANDLE>(handle), &due, 0, nullptr, nullptr, nullptr, 0);
        return BionicWaitableTimerResult{
            succeeded != FALSE,
            succeeded == FALSE ? GetLastError() : ERROR_SUCCESS};
    };
    api.wait = [](void* handle) {
        const DWORD result =
            WaitForSingleObject(static_cast<HANDLE>(handle), INFINITE);
        return BionicWaitableTimerResult{
            result == WAIT_OBJECT_0,
            result == WAIT_FAILED ? GetLastError() : result};
    };
    api.close = [](void* handle) {
        const BOOL succeeded = CloseHandle(static_cast<HANDLE>(handle));
        return BionicWaitableTimerResult{
            succeeded != FALSE,
            succeeded == FALSE ? GetLastError() : ERROR_SUCCESS};
    };
    return api;
}
#endif

class LocalWaitableTimer final {
public:
    LocalWaitableTimer(const BionicWaitableTimerApi* api,
                       BionicWaitableTimerApi::Handle handle) noexcept
        : api_(api), handle_(handle) {}
    ~LocalWaitableTimer() noexcept {
        if (handle_ != nullptr && api_ != nullptr && api_->close) {
            try {
                (void)api_->close(handle_);
            } catch (...) {
            }
        }
    }
    LocalWaitableTimer(LocalWaitableTimer&& other) noexcept
        : api_(std::exchange(other.api_, nullptr)),
          handle_(std::exchange(other.handle_, nullptr)) {}
    LocalWaitableTimer& operator=(LocalWaitableTimer&&) = delete;
    LocalWaitableTimer(const LocalWaitableTimer&) = delete;
    LocalWaitableTimer& operator=(const LocalWaitableTimer&) = delete;

    BionicWaitableTimerResult Close() noexcept {
        BionicWaitableTimerApi::Handle handle =
            std::exchange(handle_, nullptr);
        if (handle == nullptr || api_ == nullptr || !api_->close)
            return {false, ERROR_INVALID_FUNCTION};
        try {
            return api_->close(handle);
        } catch (...) {
            return {false, ERROR_UNHANDLED_EXCEPTION};
        }
    }

private:
    const BionicWaitableTimerApi* api_ = nullptr;
    BionicWaitableTimerApi::Handle handle_ = nullptr;
};

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

std::string NativeError(std::string operation, std::uint32_t error) {
    return std::move(operation) + " failed with native error " +
           std::to_string(error);
}

bool CloseAfterFailure(LocalWaitableTimer* timer, std::string* error,
                       std::string failure) {
    const BionicWaitableTimerResult closed = timer->Close();
    if (!closed.succeeded) {
        failure += "; close failed with native error " +
                   std::to_string(closed.native_error);
    }
    SetError(error, std::move(failure));
    return false;
}

bool HighResolutionNanosleep(const BionicWaitableTimerApi& api,
                             std::uint64_t nanoseconds,
                             std::string* error) {
    const BionicWaitableTimerCreateResult created =
        api.create_high_resolution();
    if (created.handle == nullptr) {
        SetError(error, NativeError(
                            "bionic nanosleep high-resolution timer create",
                            created.native_error));
        return false;
    }
    LocalWaitableTimer timer(&api, created.handle);
    const std::uint64_t ticks = nanoseconds / kNanosecondsPerTick +
                                (nanoseconds % kNanosecondsPerTick != 0);
    const std::int64_t relative_due_time =
        -static_cast<std::int64_t>(ticks);
    const BionicWaitableTimerResult set =
        api.set_relative_100ns(created.handle, relative_due_time);
    if (!set.succeeded) {
        return CloseAfterFailure(
            &timer, error,
            NativeError("bionic nanosleep high-resolution timer set",
                        set.native_error));
    }
    const BionicWaitableTimerResult waited = api.wait(created.handle);
    if (!waited.succeeded) {
        return CloseAfterFailure(
            &timer, error,
            NativeError("bionic nanosleep high-resolution timer wait",
                        waited.native_error));
    }
    // Close is part of the operation, before remainder clearing and success
    // telemetry. A close failure therefore leaves both unpublished and the
    // guest remainder unchanged; the guard has relinquished the handle so the
    // failed CloseHandle attempt is never repeated.
    const BionicWaitableTimerResult closed = timer.Close();
    if (!closed.succeeded) {
        SetError(error,
                 NativeError("bionic nanosleep high-resolution timer close",
                             closed.native_error));
        return false;
    }
    return true;
}

}  // namespace

bool BionicTime::SleepForNanoseconds(std::uint64_t nanoseconds,
                                     std::string* error) {
    const auto duration = std::chrono::nanoseconds(nanoseconds);
    if (nanosleep_test_backend_) {
        nanosleep_test_backend_(duration);
    } else if (nanosleep_backend_ == BionicNanosleepBackend::kSleepFor) {
        std::this_thread::sleep_for(duration);
    } else if (nanoseconds != 0 &&
               !HighResolutionNanosleep(waitable_timer_api_, nanoseconds,
                                        error)) {
        return false;
    }
    return true;
}

bool BionicTime::ValidateConfiguration(std::string* error) {
    if (nanosleep_callsite_telemetry_enabled_) {
        std::puts(
            "ISOMR_NANOSLEEP_CALLSITE_CONFIG caller=module-relative parent=validated-one-frame-x29-record host-addresses=none top=8 per-request-lines=off");
    }
    if (nanosleep_backend_ == BionicNanosleepBackend::kSleepFor) {
        std::puts(
            "ISOMR_NANOSLEEP_BACKEND requested=sleep-for effective=sleep-for");
        return true;
    }
    const bool any_api =
        static_cast<bool>(waitable_timer_api_.create_high_resolution) ||
        static_cast<bool>(waitable_timer_api_.set_relative_100ns) ||
        static_cast<bool>(waitable_timer_api_.wait) ||
        static_cast<bool>(waitable_timer_api_.close);
    if (!any_api) waitable_timer_api_ = NativeWaitableTimerApi();
    if (!waitable_timer_api_.create_high_resolution ||
        !waitable_timer_api_.set_relative_100ns ||
        !waitable_timer_api_.wait || !waitable_timer_api_.close) {
        std::puts(
            "ISOMR_NANOSLEEP_BACKEND requested=high-resolution-waitable effective=unsupported");
        SetError(error, "high-resolution waitable timer API is incomplete");
        return false;
    }
    const BionicWaitableTimerCreateResult created =
        waitable_timer_api_.create_high_resolution();
    if (created.handle == nullptr) {
        std::puts(
            "ISOMR_NANOSLEEP_BACKEND requested=high-resolution-waitable effective=unsupported");
        SetError(error, NativeError(
                            "high-resolution waitable timer capability probe",
                            created.native_error));
        return false;
    }
    LocalWaitableTimer timer(&waitable_timer_api_, created.handle);
    const BionicWaitableTimerResult closed = timer.Close();
    if (!closed.succeeded) {
        std::puts(
            "ISOMR_NANOSLEEP_BACKEND requested=high-resolution-waitable effective=unsupported");
        SetError(error,
                 NativeError("high-resolution waitable timer probe close",
                             closed.native_error));
        return false;
    }
    std::puts(
        "ISOMR_NANOSLEEP_BACKEND requested=high-resolution-waitable effective=high-resolution-waitable");
    return true;
}


int BionicTime::Sleep(void* context, std::uint64_t ns, char* error, std::size_t size) noexcept {
    try {
        std::string message;
        if (static_cast<BionicTime*>(context)->SleepForNanoseconds(ns, &message)) return 1;
        std::snprintf(error, size, "%s", message.c_str());
    } catch (...) {
        std::snprintf(error, size, "native sleep backend threw an exception");
    }
    return 0;
}
int BionicTime::Now(void* context, std::int64_t* out) noexcept {
    try {
        auto& clock = static_cast<BionicTime*>(context)->nanosleep_telemetry_clock_;
        const auto now = clock ? clock() : std::chrono::steady_clock::now();
        *out = std::chrono::duration_cast<std::chrono::nanoseconds>(now.time_since_epoch()).count();
        return 1;
    } catch (...) { return 0; }
}
int BionicTime::Parent(void* context, std::uint64_t fp, std::uint64_t* out) noexcept {
    auto* self = static_cast<BionicTime*>(context);
    std::array<std::uint64_t, 2> record{};
    if (!self->heap_ || !self->memory_ ||
        !self->heap_->IsReadableRange(fp, sizeof(record)) ||
        !self->memory_->Read(fp, record.data(), sizeof(record))) return 0;
    *out = record[1];
    return 1;
}

bool BionicTime::RegisterImports(Aarch64ImportRegistry* imports, std::string* error) {
    if (!heap_ || !memory_ || !threads_) return false;
    if (!fixture_)
        fixture_ = std::make_unique<RustModules>(heap_, memory_, threads_, nullptr, nullptr, get());
    return fixture_->RegisterSubset(imports, error, {
        "clock_gettime", "clock_getres", "clock", "gettimeofday", "time",
        "strptime", "strftime", "strftime_l", "localtime", "gmtime", "mktime",
        "difftime", "nanosleep", "usleep"});
}

bool BionicTime::Lifecycle(std::uint32_t op, std::size_t* count, std::string* error) const {
    char message[256]{};
    std::size_t ignored = 0;
    if (armr_time_lifecycle(get(), host_.get(), op, count ? count : &ignored, message, sizeof(message)))
        return true;
    if (error) *error = message;
    return false;
}
bool BionicTime::AttachCurrentThread(std::string* error) { return Lifecycle(0, nullptr, error); }
bool BionicTime::DetachCurrentThread(std::string* error) { return Lifecycle(1, nullptr, error); }
bool BionicTime::Shutdown(std::string* error) { return Lifecycle(2, nullptr, error); }
std::size_t BionicTime::result_count() const {
    std::size_t count = 0;
    (void)Lifecycle(3, &count, nullptr);
    return count;
}

static_assert(sizeof(NanosleepCallsiteTelemetrySnapshot) == 8352);
static_assert(sizeof(NanosleepCallsiteTelemetryBucket) == 64);
static_assert(sizeof(NanosleepCallsiteTelemetryOverflow) == 5);
bool BionicTime::AccumulateNanosleepCallsiteTelemetryForTesting(
    NanosleepCallsiteTelemetryBucket* target, std::uint64_t ns, std::uint64_t body,
    NanosleepCallsiteTelemetryOverflow* overflow) noexcept {
    return target && overflow && armr_time_add(target, ns, body, overflow) != 0;
}
NanosleepCallsiteTelemetryToken BionicTime::BeginNanosleepCallsiteTelemetry() noexcept {
    const auto generation = armr_time_begin(get());
    return {generation, generation != 0};
}
NanosleepCallsiteTelemetrySnapshot BionicTime::EndNanosleepCallsiteTelemetry(
    NanosleepCallsiteTelemetryToken token) noexcept {
    NanosleepCallsiteTelemetrySnapshot snapshot{};
    if (token.active) armr_time_end(get(), token.generation, &snapshot);
    return snapshot;
}

}  // namespace isomr
