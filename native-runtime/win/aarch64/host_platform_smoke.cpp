// Checks the host layer (host_platform.h) on the machine it runs on. Each
// line prints PASS or FAIL; the last line is ISOMR_HOST_PLATFORM_SMOKE=pass
// only when every check passed. Runs on Windows and Linux.

#include "host_platform.h"
#include "native_callback_timing.h"

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <mutex>
#include <fstream>
#include <string>
#include <thread>
#include <vector>

namespace host = isomr::host;

namespace {

int g_failures = 0;

void Check(bool condition, const char* what) {
    std::printf("%s %s\n", condition ? "PASS" : "FAIL", what);
    if (!condition) ++g_failures;
}

}  // namespace

int main() {
    // Environment.
    Check(host::SetEnv("ARMR_HOST_SMOKE", "42"), "set a variable");
    Check(host::Env("ARMR_HOST_SMOKE") == "42" &&
              host::EnvSet("ARMR_HOST_SMOKE") &&
              host::EnvFlag("ARMR_HOST_SMOKE") &&
              host::EnvInt("ARMR_HOST_SMOKE", -1) == 42,
          "read it back as text, flag and number");
    Check(host::SetEnv("ARMR_HOST_SMOKE", "0") &&
              !host::EnvFlag("ARMR_HOST_SMOKE"),
          "a value starting with 0 is not a flag");
    Check(host::SetEnv("ARMR_HOST_SMOKE", "12abc") &&
              host::EnvInt("ARMR_HOST_SMOKE", -1) == 12,
          "trailing text after the digits is ignored");
    Check(host::SetEnv("ARMR_HOST_SMOKE", nullptr) &&
              !host::EnvSet("ARMR_HOST_SMOKE") &&
              host::EnvInt("ARMR_HOST_SMOKE", 7) == 7,
          "a removed variable reads as unset");

    // Time.
    const std::uint64_t tick_before = host::TickMilliseconds();
    const std::uint64_t mono_before = host::MonotonicTime100ns(false);
    const std::uint64_t boot_before = host::MonotonicTime100ns(true);
    host::SleepMilliseconds(30);
    const std::uint64_t mono_after = host::MonotonicTime100ns(false);
    const std::uint64_t elapsed_100ns = mono_after - mono_before;
    Check(elapsed_100ns >= 250000 && elapsed_100ns < 50000000,
          "a 30 ms sleep takes 25 ms to 5 s on the monotonic clock");
    Check(host::TickMilliseconds() >= tick_before + 25,
          "the millisecond tick moves with it");
    Check(host::MonotonicTime100ns(true) >= boot_before,
          "the clock that counts suspend time never goes back");
    // Exact production watchdog limits; subtraction avoids addition overflow.
    using namespace isomr::activity_host;
    Check(!DeadlineReached(100,30099,kCallbackDeadlineMs) && DeadlineReached(100,30100,kCallbackDeadlineMs) &&
              RemainingMilliseconds(100,30099,kCallbackDeadlineMs)==1 &&
              !DeadlineReached(100,3099,kCancellationTimeoutMs) && DeadlineReached(100,3100,kCancellationTimeoutMs) &&
              DeadlineReached(100,99,kCallbackDeadlineMs) && DeadlineReached(100,99,kCancellationTimeoutMs),
          "callback deadline 30000 ms and cancellation 3000 ms exact boundaries and reversal fail closed");
    const auto cross_start=host::TickMilliseconds();
    std::uint64_t cross_sample=0;
    std::thread clock_probe([&]{cross_sample=host::TickMilliseconds();});
    clock_probe.join();
    const auto cross_end=host::TickMilliseconds();
    Check(cross_start<=cross_sample && cross_sample<=cross_end &&
              ElapsedMilliseconds(cross_start,cross_end)>=ElapsedMilliseconds(cross_start,cross_sample),
          "watchdog host tick ordered across actual owner and monitor-like threads");
    // The production monitor's timed pause must leave the state lock
    // available for owner completion. Test the same helper with a real peer
    // and real host sleep, rather than assuming an implementation of wait_for.
    std::mutex callback_mutex;
    std::unique_lock callback_lock(callback_mutex);
    bool peer_acquired=false;
    std::uint32_t requested_delay=0;
    PauseCallbackMonitor(callback_lock,25,[&](std::uint32_t delay) {
        requested_delay=delay;
        std::thread owner([&]{
            if(callback_mutex.try_lock()) {
                peer_acquired=true;
                callback_mutex.unlock();
            }
        });
        owner.join();
        host::SleepMilliseconds(delay);
    });
    Check(peer_acquired && requested_delay==10 && callback_lock.owns_lock(),
          "callback monitor host sleep leaves the watch mutex available and reacquires after pause");
    PauseCallbackMonitor(callback_lock,1,[&](std::uint32_t delay) {requested_delay=delay;});
    Check(requested_delay==1 && callback_lock.owns_lock(),"callback poll respects the remaining deadline");
    callback_lock.unlock();
    // 2020-01-01 in 100 ns units since 1601-01-01.
    Check(host::SystemTime100nsSince1601() > 132223104000000000ULL,
          "wall-clock time is after 2020");
    std::uint64_t kernel = 0;
    std::uint64_t user = 0;
    // Windows charges CPU time in whole scheduler ticks (about 15.6 ms), so a
    // fast machine can finish a fixed loop with nothing charged yet. Spin until
    // some time shows up, for at most two seconds.
    volatile std::uint64_t spin = 0;
    bool thread_time_read = false;
    const std::uint64_t spin_started = host::TickMilliseconds();
    do {
        for (int i = 0; i < 1000000; ++i) spin = spin + static_cast<std::uint64_t>(i);
        thread_time_read = host::CurrentThreadCpuTime100ns(&kernel, &user);
    } while (thread_time_read && kernel + user == 0 &&
             host::TickMilliseconds() - spin_started < 2000);
    Check(thread_time_read && kernel + user > 0,
          "this thread has used CPU time");
    Check(host::ProcessCpuTime100ns(&kernel, &user) && kernel + user > 0,
          "the process has used CPU time");

    // Process and threads.
    Check(host::CurrentProcessId() != 0, "process id");
    const std::uint64_t main_thread = host::CurrentThreadId();
    std::uint64_t other_thread = 0;
    std::thread([&] { other_thread = host::CurrentThreadId(); }).join();
    Check(main_thread != 0 && other_thread != 0 && other_thread != main_thread,
          "threads have distinct ids");
    Check(host::AvailableProcessorCount() >= 1 &&
              host::ProcessAffinityMask() != 0,
          "at least one usable processor");
    Check(host::CurrentProcessorNumber() < 4096, "current processor number");
    const std::uint64_t page = host::PageSize();
    Check(page >= 4096 && (page & (page - 1)) == 0,
          "page size is a power of two of at least 4 KiB");
    Check(host::SetCurrentThreadName("armr-smoke"), "name this thread");
    host::MemoryStatus memory{};
    Check(host::QueryMemoryStatus(&memory) && memory.total_physical > 0 &&
              memory.available_physical <= memory.total_physical,
          "memory status");
    host::ThreadCpuClock clock{};
    std::atomic<bool> opened{false};
    std::atomic<bool> release{false};
    std::thread worker([&] {
        clock = host::OpenCurrentThreadCpuClock();
        opened = true;
        volatile std::uint64_t work = 0;
        while (!release) work = work + 1;
    });
    while (!opened) host::YieldThread();
    host::SleepMilliseconds(20);
    Check(clock.valid() && host::ReadThreadCpuTime100ns(clock, &kernel, &user) &&
              kernel + user > 0,
          "another thread's CPU time can be read");
    release = true;
    worker.join();
    host::CloseThreadCpuClock(clock);

    // Randomness.
    std::uint8_t random_a[32]{};
    std::uint8_t random_b[32]{};
    Check(host::RandomBytes(random_a, sizeof(random_a)) &&
              host::RandomBytes(random_b, sizeof(random_b)) &&
              std::memcmp(random_a, random_b, sizeof(random_a)) != 0,
          "two random draws differ");

    // Virtual memory.
    const std::size_t size = static_cast<std::size_t>(page) * 4;
    auto* pages = static_cast<std::uint8_t*>(
        host::AllocatePages(size, host::Protection::kReadWrite));
    bool zeroed = pages != nullptr;
    for (std::size_t i = 0; zeroed && i < size; ++i) zeroed = pages[i] == 0;
    Check(zeroed, "allocated pages start zeroed");
    if (pages != nullptr) pages[0] = 1;
    Check(pages != nullptr &&
              host::ProtectPages(pages, size, host::Protection::kRead) &&
              host::ProtectPages(pages, size, host::Protection::kReadWrite) &&
              host::FreePages(pages, size),
          "protect and free pages");
    auto* reserved = static_cast<std::uint8_t*>(host::ReservePages(size));
    bool reserve_ok = reserved != nullptr &&
                      host::CommitPages(reserved, static_cast<std::size_t>(page));
    if (reserve_ok) reserved[10] = 0x5a;
    reserve_ok = reserve_ok &&
                 host::DecommitPages(reserved, static_cast<std::size_t>(page)) &&
                 host::CommitPages(reserved, static_cast<std::size_t>(page)) &&
                 reserved[10] == 0;
    Check(reserve_ok, "decommitted pages read back zero after a new commit");
    Check(reserved != nullptr && host::ReleaseReservedPages(reserved, size),
          "release the reservation");

    // Paths and files.
    const std::string executable_directory = host::ExecutableDirectory();
    Check(!executable_directory.empty() &&
              host::IsDirectory(executable_directory),
          "the executable's directory exists");
    Check(host::IsDirectory(host::CurrentDirectory()),
          "the working directory exists");
    const std::filesystem::path file =
        std::filesystem::temp_directory_path() / "armr-host-smoke.bin";
    {
        std::ofstream out(file, std::ios::binary);
        out << "armr";
    }
    std::vector<std::uint8_t> bytes;
    std::string error;
    const std::string file_utf8 = host::PathToUtf8(file.wstring());
    Check(host::PathExists(file_utf8) && !host::IsDirectory(file_utf8) &&
              host::ReadWholeFile(file_utf8, 1024, &bytes, &error) &&
              bytes.size() == 4 && std::memcmp(bytes.data(), "armr", 4) == 0,
          "read a whole file");
    Check(!host::ReadWholeFile(file_utf8, 3, &bytes, &error),
          "a file over the size limit is refused");
    std::filesystem::remove(file);
    const std::string text = "caf\xc3\xa9/\xe6\x97\xa5\xe6\x9c\xac/\xf0\x9f\x8e\xae";
    Check(host::PathToUtf8(host::PathFromUtf8(text)) == text,
          "UTF-8 paths survive the round trip, including emoji");

    // Dynamic libraries.
#ifdef _WIN32
    const char* library_name = "kernel32.dll";
    const char* symbol_name = "GetTickCount64";
#else
    const char* library_name = "libc.so.6";
    const char* symbol_name = "getpid";
#endif
    void* library = host::OpenLibrary(library_name, &error);
    Check(library != nullptr &&
              host::LibrarySymbol(library, symbol_name) != nullptr &&
              host::LibrarySymbol(library, "armr_no_such_symbol") == nullptr,
          "open a system library and find a symbol");
    if (library != nullptr) host::CloseLibrary(library);
    Check(host::OpenLibrary("armr-no-such-library", &error) == nullptr &&
              !error.empty(),
          "a missing library fails with a message");

    std::printf("ISOMR_HOST_PLATFORM_SMOKE=%s (%d failure(s))\n",
                g_failures == 0 ? "pass" : "fail", g_failures);
    return g_failures == 0 ? 0 : 1;
}
