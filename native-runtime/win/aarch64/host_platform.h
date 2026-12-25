#pragma once

// Host operating-system services used by the runtime, with one Windows and
// one Linux (POSIX) implementation in host_platform.cpp.
//
// Rules: UTF-8 strings everywhere in this interface; no Win32 or POSIX types
// leak out; every function reports failure instead of pretending success.
// Behavior on Windows matches the Win32 calls these replace.

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace isomr::host {

// ---- Environment ---------------------------------------------------------

// Value of an environment variable, or empty when unset or empty.
std::string Env(const char* name);
// True when the variable is set to a non-empty value.
bool EnvSet(const char* name);
// True when the variable is set, non-empty, and does not start with '0'.
bool EnvFlag(const char* name);
// Integer value (base 10, optional sign), or `fallback` when unset or not a
// number. Trailing text after the digits is ignored, like _wtoi64.
std::int64_t EnvInt(const char* name, std::int64_t fallback);
// Sets (or, with value == nullptr, removes) a variable for this process and
// its children.
bool SetEnv(const char* name, const char* value);

// ---- Time ----------------------------------------------------------------

// Milliseconds since an arbitrary start, monotonic (GetTickCount64).
std::uint64_t TickMilliseconds();
// Monotonic time in 100 ns units. `include_suspend` false excludes time the
// machine spent asleep (QueryUnbiasedInterruptTimePrecise / CLOCK_MONOTONIC),
// true includes it (QueryInterruptTimePrecise / CLOCK_BOOTTIME).
std::uint64_t MonotonicTime100ns(bool include_suspend);
// Wall-clock time in 100 ns units since 1601-01-01 UTC (FILETIME epoch).
std::uint64_t SystemTime100nsSince1601();
// CPU time of the calling thread / the whole process, in 100 ns units.
bool CurrentThreadCpuTime100ns(std::uint64_t* kernel, std::uint64_t* user);
bool ProcessCpuTime100ns(std::uint64_t* kernel, std::uint64_t* user);
void SleepMilliseconds(std::uint32_t milliseconds);
void YieldThread();

// ---- Process and threads ---------------------------------------------------

std::uint64_t CurrentThreadId();
std::uint32_t CurrentProcessId();
std::uint32_t CurrentProcessorNumber();
// Logical processors this process may run on (at least 1).
std::uint32_t AvailableProcessorCount();
// Bit mask of processors this process may run on (first 64).
std::uint64_t ProcessAffinityMask();
std::uint64_t PageSize();
// Best effort; names longer than the OS allows are truncated.
bool SetCurrentThreadName(const std::string& name);
// Maps an Android nice value (-20..19) to the host thread priority of the
// calling thread. Best effort.
bool SetCurrentThreadNice(int nice);
// Restricts the calling thread to the processors in `mask`. Best effort.
bool SetCurrentThreadAffinity(std::uint64_t mask);
struct MemoryStatus {
    std::uint64_t total_physical = 0;
    std::uint64_t available_physical = 0;
    // Windows: page file (commit limit); Linux: swap.
    std::uint64_t total_swap = 0;
    std::uint64_t available_swap = 0;
};
bool QueryMemoryStatus(MemoryStatus* status);
[[noreturn]] void ExitProcessNow(int code);

// Opaque handle that lets another thread read this thread's CPU time.
struct ThreadCpuClock {
    std::uint64_t value = 0;
    bool valid() const { return value != 0; }
};
ThreadCpuClock OpenCurrentThreadCpuClock();
bool ReadThreadCpuTime100ns(ThreadCpuClock clock, std::uint64_t* kernel,
                            std::uint64_t* user);
void CloseThreadCpuClock(ThreadCpuClock clock);

// ---- Randomness --------------------------------------------------------------

// Fills the buffer from the system's cryptographic random source.
bool RandomBytes(void* buffer, std::size_t size);

// ---- Virtual memory ------------------------------------------------------------

enum class Protection { kNone, kRead, kReadWrite };
// Reserves and commits zeroed pages. Returns null on failure.
void* AllocatePages(std::size_t size, Protection protection);
bool FreePages(void* address, std::size_t size);
bool ProtectPages(void* address, std::size_t size, Protection protection);
// Address space reserved without access; commit and decommit page ranges
// inside it. Decommitted pages read back as zero after the next commit.
void* ReservePages(std::size_t size);
bool CommitPages(void* address, std::size_t size);
bool DecommitPages(void* address, std::size_t size);
bool ReleaseReservedPages(void* address, std::size_t size);

// ---- Paths and files -------------------------------------------------------------

// Directory of the running executable, without a trailing separator.
std::string ExecutableDirectory();
std::string CurrentDirectory();
bool IsDirectory(const std::string& path);
bool PathExists(const std::string& path);
// Reads a whole regular file. `max_size` guards against huge inputs.
bool ReadWholeFile(const std::string& path, std::uint64_t max_size,
                   std::vector<std::uint8_t>* bytes, std::string* error);
// The platform's preferred separator: '\\' on Windows, '/' elsewhere.
char PathSeparator();

// ---- Dynamic libraries -----------------------------------------------------------

void* OpenLibrary(const std::string& path, std::string* error);
void* LibrarySymbol(void* library, const char* name);
void CloseLibrary(void* library);

// ---- Text ------------------------------------------------------------------------

// Paths stay std::wstring in the runtime's interfaces (UTF-16 on Windows,
// UTF-32 on Linux); these convert at the OS boundary.
std::string PathToUtf8(const std::wstring& path);
std::wstring PathFromUtf8(const std::string& path);
#ifdef _WIN32
inline constexpr wchar_t kPathSeparatorW = L'\\';
std::wstring Widen(const std::string& utf8);
std::string Narrow(const std::wstring& wide);
#else
inline constexpr wchar_t kPathSeparatorW = L'/';
#endif

}  // namespace isomr::host
