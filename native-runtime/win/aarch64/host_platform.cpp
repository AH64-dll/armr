#include "host_platform.h"

#include <cerrno>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <limits>

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <bcrypt.h>
#include <realtimeapiset.h>
#else
#include <dlfcn.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <sched.h>
#include <sys/mman.h>
#include <sys/random.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/sysinfo.h>
#include <time.h>
#include <unistd.h>
#endif

namespace isomr::host {
namespace {

std::int64_t ParseLeadingInteger(const std::string& text, std::int64_t fallback,
                                 bool* parsed) {
    std::size_t i = 0;
    while (i < text.size() && (text[i] == ' ' || text[i] == '\t')) ++i;
    bool negative = false;
    if (i < text.size() && (text[i] == '+' || text[i] == '-')) {
        negative = text[i] == '-';
        ++i;
    }
    std::uint64_t value = 0;
    bool any = false;
    for (; i < text.size() && text[i] >= '0' && text[i] <= '9'; ++i) {
        any = true;
        value = value * 10U + static_cast<std::uint64_t>(text[i] - '0');
    }
    *parsed = any;
    if (!any) return fallback;
    return negative ? -static_cast<std::int64_t>(value)
                    : static_cast<std::int64_t>(value);
}

#ifndef _WIN32
std::uint64_t TimespecTo100ns(const timespec& ts) {
    return static_cast<std::uint64_t>(ts.tv_sec) * 10000000ULL +
           static_cast<std::uint64_t>(ts.tv_nsec) / 100ULL;
}

std::uint64_t TimevalTo100ns(const timeval& tv) {
    return static_cast<std::uint64_t>(tv.tv_sec) * 10000000ULL +
           static_cast<std::uint64_t>(tv.tv_usec) * 10ULL;
}

int ToPosixProtection(Protection protection) {
    switch (protection) {
        case Protection::kNone: return PROT_NONE;
        case Protection::kRead: return PROT_READ;
        case Protection::kReadWrite: return PROT_READ | PROT_WRITE;
    }
    return PROT_NONE;
}
#else
DWORD ToWin32Protection(Protection protection) {
    switch (protection) {
        case Protection::kNone: return PAGE_NOACCESS;
        case Protection::kRead: return PAGE_READONLY;
        case Protection::kReadWrite: return PAGE_READWRITE;
    }
    return PAGE_NOACCESS;
}

std::uint64_t FiletimeTo100ns(const FILETIME& value) {
    ULARGE_INTEGER large{};
    large.LowPart = value.dwLowDateTime;
    large.HighPart = value.dwHighDateTime;
    return large.QuadPart;
}
#endif

}  // namespace

// ---- Environment -----------------------------------------------------------

std::string Env(const char* name) {
    if (name == nullptr) return {};
#ifdef _WIN32
    // GetEnvironmentVariableW sees SetEnvironmentVariableW updates made in
    // this process, which the CRT's getenv copy does not.
    const std::wstring wide_name = Widen(name);
    const DWORD needed = GetEnvironmentVariableW(wide_name.c_str(), nullptr, 0);
    if (needed <= 1) return {};
    std::wstring value(needed, L'\0');
    const DWORD length =
        GetEnvironmentVariableW(wide_name.c_str(), value.data(), needed);
    if (length == 0 || length >= needed) return {};
    value.resize(length);
    return Narrow(value);
#else
    const char* value = std::getenv(name);
    return value != nullptr ? std::string(value) : std::string();
#endif
}

bool EnvSet(const char* name) { return !Env(name).empty(); }

bool EnvFlag(const char* name) {
    const std::string value = Env(name);
    return !value.empty() && value[0] != '0';
}

std::int64_t EnvInt(const char* name, std::int64_t fallback) {
    const std::string value = Env(name);
    if (value.empty()) return fallback;
    bool parsed = false;
    const std::int64_t result = ParseLeadingInteger(value, 0, &parsed);
    // _wtoi64 yields 0 for non-numeric text; keep that for compatibility.
    return parsed ? result : 0;
}

bool SetEnv(const char* name, const char* value) {
    if (name == nullptr) return false;
#ifdef _WIN32
    const std::wstring wide_name = Widen(name);
    if (value == nullptr)
        return SetEnvironmentVariableW(wide_name.c_str(), nullptr) != FALSE;
    return SetEnvironmentVariableW(wide_name.c_str(), Widen(value).c_str()) !=
           FALSE;
#else
    if (value == nullptr) return unsetenv(name) == 0;
    return setenv(name, value, 1) == 0;
#endif
}

// ---- Time --------------------------------------------------------------------

std::uint64_t TickMilliseconds() {
#ifdef _WIN32
    return GetTickCount64();
#else
    timespec ts{};
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return static_cast<std::uint64_t>(ts.tv_sec) * 1000ULL +
           static_cast<std::uint64_t>(ts.tv_nsec) / 1000000ULL;
#endif
}

std::uint64_t MonotonicTime100ns(bool include_suspend) {
#ifdef _WIN32
    ULONGLONG ticks = 0;
    if (include_suspend)
        QueryInterruptTimePrecise(&ticks);
    else
        QueryUnbiasedInterruptTimePrecise(&ticks);
    return ticks;
#else
    timespec ts{};
    clock_gettime(include_suspend ? CLOCK_BOOTTIME : CLOCK_MONOTONIC, &ts);
    return TimespecTo100ns(ts);
#endif
}

std::uint64_t SystemTime100nsSince1601() {
#ifdef _WIN32
    FILETIME value{};
    GetSystemTimePreciseAsFileTime(&value);
    return FiletimeTo100ns(value);
#else
    // 1601-01-01 to 1970-01-01 is 11644473600 seconds.
    timespec ts{};
    clock_gettime(CLOCK_REALTIME, &ts);
    return TimespecTo100ns(ts) + 116444736000000000ULL;
#endif
}

bool CurrentThreadCpuTime100ns(std::uint64_t* kernel, std::uint64_t* user) {
    if (kernel == nullptr || user == nullptr) return false;
#ifdef _WIN32
    FILETIME creation{}, exit{}, kernel_time{}, user_time{};
    if (!GetThreadTimes(GetCurrentThread(), &creation, &exit, &kernel_time,
                        &user_time))
        return false;
    *kernel = FiletimeTo100ns(kernel_time);
    *user = FiletimeTo100ns(user_time);
    return true;
#else
    rusage usage{};
    if (getrusage(RUSAGE_THREAD, &usage) != 0) return false;
    *kernel = TimevalTo100ns(usage.ru_stime);
    *user = TimevalTo100ns(usage.ru_utime);
    return true;
#endif
}

bool ProcessCpuTime100ns(std::uint64_t* kernel, std::uint64_t* user) {
    if (kernel == nullptr || user == nullptr) return false;
#ifdef _WIN32
    FILETIME creation{}, exit{}, kernel_time{}, user_time{};
    if (!GetProcessTimes(GetCurrentProcess(), &creation, &exit, &kernel_time,
                         &user_time))
        return false;
    *kernel = FiletimeTo100ns(kernel_time);
    *user = FiletimeTo100ns(user_time);
    return true;
#else
    rusage usage{};
    if (getrusage(RUSAGE_SELF, &usage) != 0) return false;
    *kernel = TimevalTo100ns(usage.ru_stime);
    *user = TimevalTo100ns(usage.ru_utime);
    return true;
#endif
}

void SleepMilliseconds(std::uint32_t milliseconds) {
#ifdef _WIN32
    Sleep(milliseconds);
#else
    timespec ts{};
    ts.tv_sec = static_cast<time_t>(milliseconds / 1000U);
    ts.tv_nsec = static_cast<long>(milliseconds % 1000U) * 1000000L;
    while (nanosleep(&ts, &ts) != 0 && errno == EINTR) {
    }
#endif
}

void YieldThread() {
#ifdef _WIN32
    SwitchToThread();
#else
    sched_yield();
#endif
}

// ---- Process and threads ---------------------------------------------------------

std::uint64_t CurrentThreadId() {
#ifdef _WIN32
    return GetCurrentThreadId();
#else
    return static_cast<std::uint64_t>(syscall(SYS_gettid));
#endif
}

std::uint32_t CurrentProcessId() {
#ifdef _WIN32
    return GetCurrentProcessId();
#else
    return static_cast<std::uint32_t>(getpid());
#endif
}

std::uint32_t CurrentProcessorNumber() {
#ifdef _WIN32
    return GetCurrentProcessorNumber();
#else
    const int cpu = sched_getcpu();
    return cpu < 0 ? 0U : static_cast<std::uint32_t>(cpu);
#endif
}

std::uint64_t ProcessAffinityMask() {
#ifdef _WIN32
    DWORD_PTR process_mask = 0;
    DWORD_PTR system_mask = 0;
    if (!GetProcessAffinityMask(GetCurrentProcess(), &process_mask,
                                &system_mask) ||
        process_mask == 0)
        return 1;
    return static_cast<std::uint64_t>(process_mask);
#else
    cpu_set_t set;
    CPU_ZERO(&set);
    if (sched_getaffinity(0, sizeof(set), &set) != 0) return 1;
    std::uint64_t mask = 0;
    for (int cpu = 0; cpu < 64; ++cpu)
        if (CPU_ISSET(cpu, &set)) mask |= 1ULL << cpu;
    return mask == 0 ? 1 : mask;
#endif
}

std::uint32_t AvailableProcessorCount() {
    std::uint64_t mask = ProcessAffinityMask();
    std::uint32_t count = 0;
    while (mask != 0) {
        count += static_cast<std::uint32_t>(mask & 1U);
        mask >>= 1U;
    }
    return count == 0 ? 1 : count;
}

std::uint64_t PageSize() {
#ifdef _WIN32
    SYSTEM_INFO info{};
    GetNativeSystemInfo(&info);
    return info.dwPageSize;
#else
    const long size = sysconf(_SC_PAGESIZE);
    return size > 0 ? static_cast<std::uint64_t>(size) : 4096U;
#endif
}

bool SetCurrentThreadName(const std::string& name) {
#ifdef _WIN32
    using SetDescription = HRESULT(WINAPI*)(HANDLE, PCWSTR);
    // SetThreadDescription exists from Windows 10 1607; look it up so older
    // systems and toolchains without the declaration still work.
    const HMODULE kernel = GetModuleHandleW(L"kernel32.dll");
    if (kernel == nullptr) return false;
    const auto set_description = reinterpret_cast<SetDescription>(
        reinterpret_cast<void*>(GetProcAddress(kernel, "SetThreadDescription")));
    if (set_description == nullptr) return false;
    return SUCCEEDED(set_description(GetCurrentThread(), Widen(name).c_str()));
#else
    // Linux limits names to 15 bytes plus NUL.
    const std::string truncated = name.substr(0, 15);
    return pthread_setname_np(pthread_self(), truncated.c_str()) == 0;
#endif
}

bool SetCurrentThreadNice(int nice) {
#ifdef _WIN32
    int priority = THREAD_PRIORITY_NORMAL;
    if (nice <= -10)
        priority = THREAD_PRIORITY_HIGHEST;
    else if (nice < 0)
        priority = THREAD_PRIORITY_ABOVE_NORMAL;
    else if (nice >= 10)
        priority = THREAD_PRIORITY_LOWEST;
    else if (nice > 0)
        priority = THREAD_PRIORITY_BELOW_NORMAL;
    return SetThreadPriority(GetCurrentThread(), priority) != FALSE;
#else
    // Raising priority needs privileges; lowering always works. Ignore EPERM
    // so a game asking for a higher priority keeps running normally.
    if (setpriority(PRIO_PROCESS, static_cast<id_t>(syscall(SYS_gettid)),
                    nice) == 0)
        return true;
    return errno == EPERM || errno == EACCES;
#endif
}

bool SetCurrentThreadAffinity(std::uint64_t mask) {
    if (mask == 0) return false;
#ifdef _WIN32
    return SetThreadAffinityMask(GetCurrentThread(),
                                 static_cast<DWORD_PTR>(mask)) != 0;
#else
    cpu_set_t set;
    CPU_ZERO(&set);
    for (int cpu = 0; cpu < 64; ++cpu)
        if ((mask >> cpu) & 1ULL) CPU_SET(cpu, &set);
    return pthread_setaffinity_np(pthread_self(), sizeof(set), &set) == 0;
#endif
}

bool QueryMemoryStatus(MemoryStatus* status) {
    if (status == nullptr) return false;
#ifdef _WIN32
    MEMORYSTATUSEX memory{};
    memory.dwLength = sizeof(memory);
    if (!GlobalMemoryStatusEx(&memory)) return false;
    status->total_physical = memory.ullTotalPhys;
    status->available_physical = memory.ullAvailPhys;
    status->total_swap = memory.ullTotalPageFile;
    status->available_swap = memory.ullAvailPageFile;
    return true;
#else
    struct sysinfo info {};
    if (sysinfo(&info) != 0) return false;
    const std::uint64_t unit = info.mem_unit == 0 ? 1 : info.mem_unit;
    status->total_physical = static_cast<std::uint64_t>(info.totalram) * unit;
    status->available_physical =
        (static_cast<std::uint64_t>(info.freeram) +
         static_cast<std::uint64_t>(info.bufferram)) * unit;
    status->total_swap = static_cast<std::uint64_t>(info.totalswap) * unit;
    status->available_swap = static_cast<std::uint64_t>(info.freeswap) * unit;
    return true;
#endif
}

void ExitProcessNow(int code) {
#ifdef _WIN32
    ExitProcess(static_cast<UINT>(code));
#else
    std::fflush(nullptr);
    _exit(code);
#endif
}

ThreadCpuClock OpenCurrentThreadCpuClock() {
    ThreadCpuClock clock;
#ifdef _WIN32
    HANDLE duplicate = nullptr;
    if (DuplicateHandle(GetCurrentProcess(), GetCurrentThread(),
                        GetCurrentProcess(), &duplicate,
                        THREAD_QUERY_LIMITED_INFORMATION, FALSE, 0) &&
        duplicate != nullptr)
        clock.value = reinterpret_cast<std::uint64_t>(duplicate);
#else
    clockid_t id{};
    if (pthread_getcpuclockid(pthread_self(), &id) == 0)
        // Store id + 1 so that a zero clock id still reads as valid.
        clock.value = static_cast<std::uint64_t>(
                          static_cast<std::int64_t>(id)) +
                      1U;
#endif
    return clock;
}

bool ReadThreadCpuTime100ns(ThreadCpuClock clock, std::uint64_t* kernel,
                            std::uint64_t* user) {
    if (!clock.valid() || kernel == nullptr || user == nullptr) return false;
#ifdef _WIN32
    FILETIME creation{}, exit{}, kernel_time{}, user_time{};
    if (!GetThreadTimes(reinterpret_cast<HANDLE>(clock.value), &creation,
                        &exit, &kernel_time, &user_time))
        return false;
    *kernel = FiletimeTo100ns(kernel_time);
    *user = FiletimeTo100ns(user_time);
    return true;
#else
    // POSIX thread CPU clocks do not split kernel and user time; report it
    // all as user time.
    timespec ts{};
    const auto id = static_cast<clockid_t>(
        static_cast<std::int64_t>(clock.value - 1U));
    if (clock_gettime(id, &ts) != 0) return false;
    *kernel = 0;
    *user = TimespecTo100ns(ts);
    return true;
#endif
}

void CloseThreadCpuClock(ThreadCpuClock clock) {
#ifdef _WIN32
    if (clock.valid()) CloseHandle(reinterpret_cast<HANDLE>(clock.value));
#else
    (void)clock;
#endif
}

// ---- Randomness -----------------------------------------------------------------

bool RandomBytes(void* buffer, std::size_t size) {
    if (size == 0) return true;
    if (buffer == nullptr) return false;
#ifdef _WIN32
    auto* bytes = static_cast<unsigned char*>(buffer);
    while (size > 0) {
        const ULONG chunk = static_cast<ULONG>(
            size > 0x7fffffffU ? 0x7fffffffU : size);
        if (BCryptGenRandom(nullptr, bytes, chunk,
                            BCRYPT_USE_SYSTEM_PREFERRED_RNG) < 0)
            return false;
        bytes += chunk;
        size -= chunk;
    }
    return true;
#else
    auto* bytes = static_cast<unsigned char*>(buffer);
    while (size > 0) {
        const ssize_t got = getrandom(bytes, size, 0);
        if (got < 0) {
            if (errno == EINTR) continue;
            return false;
        }
        bytes += got;
        size -= static_cast<std::size_t>(got);
    }
    return true;
#endif
}

// ---- Virtual memory -----------------------------------------------------------------

void* AllocatePages(std::size_t size, Protection protection) {
    if (size == 0) return nullptr;
#ifdef _WIN32
    return VirtualAlloc(nullptr, size, MEM_RESERVE | MEM_COMMIT,
                        ToWin32Protection(protection));
#else
    void* address = mmap(nullptr, size, ToPosixProtection(protection),
                         MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    return address == MAP_FAILED ? nullptr : address;
#endif
}

bool FreePages(void* address, std::size_t size) {
    if (address == nullptr) return true;
#ifdef _WIN32
    (void)size;
    return VirtualFree(address, 0, MEM_RELEASE) != FALSE;
#else
    return munmap(address, size) == 0;
#endif
}

bool ProtectPages(void* address, std::size_t size, Protection protection) {
    if (address == nullptr || size == 0) return false;
#ifdef _WIN32
    DWORD previous = 0;
    return VirtualProtect(address, size, ToWin32Protection(protection),
                          &previous) != FALSE;
#else
    return mprotect(address, size, ToPosixProtection(protection)) == 0;
#endif
}

void* ReservePages(std::size_t size) {
    if (size == 0) return nullptr;
#ifdef _WIN32
    return VirtualAlloc(nullptr, size, MEM_RESERVE, PAGE_NOACCESS);
#else
    void* address = mmap(nullptr, size, PROT_NONE,
                         MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
    return address == MAP_FAILED ? nullptr : address;
#endif
}

bool CommitPages(void* address, std::size_t size) {
    if (address == nullptr || size == 0) return false;
#ifdef _WIN32
    return VirtualAlloc(address, size, MEM_COMMIT, PAGE_READWRITE) != nullptr;
#else
    return mprotect(address, size, PROT_READ | PROT_WRITE) == 0;
#endif
}

bool DecommitPages(void* address, std::size_t size) {
    if (address == nullptr || size == 0) return false;
#ifdef _WIN32
    return VirtualFree(address, size, MEM_DECOMMIT) != FALSE;
#else
    // Drop the contents (zero on next touch) and the access.
    if (madvise(address, size, MADV_DONTNEED) != 0) return false;
    return mprotect(address, size, PROT_NONE) == 0;
#endif
}

bool ReleaseReservedPages(void* address, std::size_t size) {
    if (address == nullptr) return true;
#ifdef _WIN32
    (void)size;
    return VirtualFree(address, 0, MEM_RELEASE) != FALSE;
#else
    return munmap(address, size) == 0;
#endif
}

// ---- Paths and files -----------------------------------------------------------------

char PathSeparator() {
#ifdef _WIN32
    return '\\';
#else
    return '/';
#endif
}

std::string ExecutableDirectory() {
#ifdef _WIN32
    std::wstring path(32768, L'\0');
    const DWORD length = GetModuleFileNameW(
        nullptr, path.data(), static_cast<DWORD>(path.size()));
    if (length == 0 || length >= path.size()) return {};
    path.resize(length);
    const std::size_t slash = path.find_last_of(L"\\/");
    return slash == std::wstring::npos ? std::string()
                                       : Narrow(path.substr(0, slash));
#else
    char buffer[PATH_MAX] = {0};
    const ssize_t length = readlink("/proc/self/exe", buffer, sizeof(buffer) - 1);
    if (length <= 0) return {};
    std::string path(buffer, static_cast<std::size_t>(length));
    const std::size_t slash = path.find_last_of('/');
    return slash == std::string::npos ? std::string() : path.substr(0, slash);
#endif
}

std::string CurrentDirectory() {
#ifdef _WIN32
    const DWORD needed = GetCurrentDirectoryW(0, nullptr);
    if (needed == 0) return {};
    std::wstring path(needed, L'\0');
    const DWORD length = GetCurrentDirectoryW(needed, path.data());
    if (length == 0 || length >= needed) return {};
    path.resize(length);
    return Narrow(path);
#else
    char buffer[PATH_MAX] = {0};
    return getcwd(buffer, sizeof(buffer)) != nullptr ? std::string(buffer)
                                                     : std::string();
#endif
}

bool IsDirectory(const std::string& path) {
#ifdef _WIN32
    const DWORD attributes = GetFileAttributesW(Widen(path).c_str());
    return attributes != INVALID_FILE_ATTRIBUTES &&
           (attributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
#else
    struct stat info {};
    return stat(path.c_str(), &info) == 0 && S_ISDIR(info.st_mode);
#endif
}

bool PathExists(const std::string& path) {
#ifdef _WIN32
    return GetFileAttributesW(Widen(path).c_str()) != INVALID_FILE_ATTRIBUTES;
#else
    struct stat info {};
    return stat(path.c_str(), &info) == 0;
#endif
}

bool ReadWholeFile(const std::string& path, std::uint64_t max_size,
                   std::vector<std::uint8_t>* bytes, std::string* error) {
    if (bytes == nullptr) return false;
    const auto fail = [&](const std::string& message) {
        if (error != nullptr) *error = message + ": " + path;
        return false;
    };
#ifdef _WIN32
    HANDLE file = CreateFileW(Widen(path).c_str(), GENERIC_READ,
                              FILE_SHARE_READ, nullptr, OPEN_EXISTING,
                              FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE)
        return fail("cannot open file (Windows error " +
                    std::to_string(GetLastError()) + ")");
    LARGE_INTEGER size{};
    if (!GetFileSizeEx(file, &size) || size.QuadPart < 0 ||
        static_cast<std::uint64_t>(size.QuadPart) > max_size) {
        CloseHandle(file);
        return fail("file is too large or its size is unknown");
    }
    try {
        bytes->resize(static_cast<std::size_t>(size.QuadPart));
    } catch (...) {
        CloseHandle(file);
        return fail("out of memory reading file");
    }
    std::size_t offset = 0;
    while (offset < bytes->size()) {
        const DWORD chunk = static_cast<DWORD>(
            bytes->size() - offset > 0x40000000U ? 0x40000000U
                                                 : bytes->size() - offset);
        DWORD read = 0;
        if (!ReadFile(file, bytes->data() + offset, chunk, &read, nullptr) ||
            read == 0) {
            CloseHandle(file);
            return fail("cannot read file");
        }
        offset += read;
    }
    CloseHandle(file);
    return true;
#else
    const int fd = open(path.c_str(), O_RDONLY | O_CLOEXEC);
    if (fd < 0) return fail(std::string("cannot open file (") +
                            std::strerror(errno) + ")");
    struct stat info {};
    if (fstat(fd, &info) != 0 || !S_ISREG(info.st_mode) || info.st_size < 0 ||
        static_cast<std::uint64_t>(info.st_size) > max_size) {
        close(fd);
        return fail("file is not a regular file or is too large");
    }
    try {
        bytes->resize(static_cast<std::size_t>(info.st_size));
    } catch (...) {
        close(fd);
        return fail("out of memory reading file");
    }
    std::size_t offset = 0;
    while (offset < bytes->size()) {
        const ssize_t got = read(fd, bytes->data() + offset,
                                 bytes->size() - offset);
        if (got < 0 && errno == EINTR) continue;
        if (got <= 0) {
            close(fd);
            return fail("cannot read file");
        }
        offset += static_cast<std::size_t>(got);
    }
    close(fd);
    return true;
#endif
}

// ---- Dynamic libraries -----------------------------------------------------------------

void* OpenLibrary(const std::string& path, std::string* error) {
#ifdef _WIN32
    HMODULE module = LoadLibraryExW(Widen(path).c_str(), nullptr,
                                    LOAD_WITH_ALTERED_SEARCH_PATH);
    if (module == nullptr && error != nullptr)
        *error = "cannot load " + path + " (Windows error " +
                 std::to_string(GetLastError()) + ")";
    return reinterpret_cast<void*>(module);
#else
    void* module = dlopen(path.c_str(), RTLD_NOW | RTLD_LOCAL);
    if (module == nullptr && error != nullptr) {
        const char* reason = dlerror();
        *error = "cannot load " + path + ": " +
                 (reason != nullptr ? reason : "unknown error");
    }
    return module;
#endif
}

void* LibrarySymbol(void* library, const char* name) {
    if (library == nullptr || name == nullptr) return nullptr;
#ifdef _WIN32
    return reinterpret_cast<void*>(
        GetProcAddress(reinterpret_cast<HMODULE>(library), name));
#else
    return dlsym(library, name);
#endif
}

void CloseLibrary(void* library) {
    if (library == nullptr) return;
#ifdef _WIN32
    FreeLibrary(reinterpret_cast<HMODULE>(library));
#else
    dlclose(library);
#endif
}

// ---- Text ------------------------------------------------------------------------

#ifdef _WIN32
std::string PathToUtf8(const std::wstring& path) { return Narrow(path); }
std::wstring PathFromUtf8(const std::string& path) { return Widen(path); }
#else
std::string PathToUtf8(const std::wstring& path) {
    std::string out;
    out.reserve(path.size());
    for (const wchar_t wc : path) {
        auto c = static_cast<std::uint32_t>(wc);
        if (c > 0x10FFFF || (c >= 0xD800 && c <= 0xDFFF)) c = 0xFFFD;
        if (c < 0x80) {
            out.push_back(static_cast<char>(c));
        } else if (c < 0x800) {
            out.push_back(static_cast<char>(0xC0 | (c >> 6)));
            out.push_back(static_cast<char>(0x80 | (c & 0x3F)));
        } else if (c < 0x10000) {
            out.push_back(static_cast<char>(0xE0 | (c >> 12)));
            out.push_back(static_cast<char>(0x80 | ((c >> 6) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | (c & 0x3F)));
        } else {
            out.push_back(static_cast<char>(0xF0 | (c >> 18)));
            out.push_back(static_cast<char>(0x80 | ((c >> 12) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | ((c >> 6) & 0x3F)));
            out.push_back(static_cast<char>(0x80 | (c & 0x3F)));
        }
    }
    return out;
}

std::wstring PathFromUtf8(const std::string& path) {
    std::wstring out;
    out.reserve(path.size());
    for (std::size_t i = 0; i < path.size();) {
        const auto b = static_cast<unsigned char>(path[i]);
        std::uint32_t c = 0xFFFD;
        std::size_t len = 1;
        if (b < 0x80) {
            c = b;
        } else if ((b >> 5) == 0x6 && i + 1 < path.size()) {
            c = ((b & 0x1FU) << 6) | (static_cast<unsigned char>(path[i + 1]) & 0x3FU);
            len = 2;
        } else if ((b >> 4) == 0xE && i + 2 < path.size()) {
            c = ((b & 0x0FU) << 12) |
                ((static_cast<unsigned char>(path[i + 1]) & 0x3FU) << 6) |
                (static_cast<unsigned char>(path[i + 2]) & 0x3FU);
            len = 3;
        } else if ((b >> 3) == 0x1E && i + 3 < path.size()) {
            c = ((b & 0x07U) << 18) |
                ((static_cast<unsigned char>(path[i + 1]) & 0x3FU) << 12) |
                ((static_cast<unsigned char>(path[i + 2]) & 0x3FU) << 6) |
                (static_cast<unsigned char>(path[i + 3]) & 0x3FU);
            len = 4;
        }
        out.push_back(static_cast<wchar_t>(c));
        i += len;
    }
    return out;
}
#endif

#ifdef _WIN32
std::wstring Widen(const std::string& utf8) {
    if (utf8.empty()) return {};
    const int needed = MultiByteToWideChar(
        CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()), nullptr, 0);
    if (needed <= 0) return {};
    std::wstring wide(static_cast<std::size_t>(needed), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, utf8.data(), static_cast<int>(utf8.size()),
                        wide.data(), needed);
    return wide;
}

std::string Narrow(const std::wstring& wide) {
    if (wide.empty()) return {};
    const int needed =
        WideCharToMultiByte(CP_UTF8, 0, wide.data(),
                            static_cast<int>(wide.size()), nullptr, 0, nullptr,
                            nullptr);
    if (needed <= 0) return {};
    std::string utf8(static_cast<std::size_t>(needed), '\0');
    WideCharToMultiByte(CP_UTF8, 0, wide.data(), static_cast<int>(wide.size()),
                        utf8.data(), needed, nullptr, nullptr);
    return utf8;
}
#endif

}  // namespace isomr::host
