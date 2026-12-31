#pragma once

// Host helpers for the zero-payload smoke tests, with one Windows and one
// POSIX implementation, so the same test source runs on both hosts.

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winioctl.h>
#define SMOKE_SEP L"\\"
#else
#include <dirent.h>
#include <fcntl.h>
#include <sched.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>
#define SMOKE_SEP L"/"
#endif

#include "host_platform.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <ctime>
#include <limits>
#include <optional>
#include <string>
#include <vector>

namespace smoke {

inline std::uint64_t Ticks() { return isomr::host::TickMilliseconds(); }
inline void SleepMs(std::uint32_t ms) { isomr::host::SleepMilliseconds(ms); }
inline void YieldThread() { isomr::host::YieldThread(); }
inline std::uint32_t ProcessId() { return isomr::host::CurrentProcessId(); }

// Local broken-down time of a Unix timestamp, straight from the host's own
// calendar API (the oracle for the guest's localtime).
struct LocalTime {
    int second = 0, minute = 0, hour = 0, month_day = 0, month = 0, year = 0,
        week_day = 0;  // month 0-11, year since 1900
    std::int64_t utc_offset = 0;
};

#ifdef _WIN32

inline bool WriteFixture(const std::wstring& path,
                         const std::vector<std::uint8_t>& bytes) {
    HANDLE file = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr,
                              CREATE_ALWAYS, FILE_ATTRIBUTE_TEMPORARY, nullptr);
    if (file == INVALID_HANDLE_VALUE) return false;
    DWORD written = 0;
    const bool ok = bytes.size() <= MAXDWORD &&
                    WriteFile(file, bytes.data(),
                              static_cast<DWORD>(bytes.size()), &written,
                              nullptr) != FALSE &&
                    written == bytes.size();
    CloseHandle(file);
    return ok;
}

inline bool ReadFixture(const std::wstring& path,
                        const std::vector<std::uint8_t>& expected) {
    HANDLE file = CreateFileW(
        path.c_str(), GENERIC_READ,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
        OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return false;
    LARGE_INTEGER size{};
    std::vector<std::uint8_t> actual(expected.size());
    DWORD read = 0;
    const bool ok =
        GetFileSizeEx(file, &size) != FALSE &&
        size.QuadPart == static_cast<LONGLONG>(expected.size()) &&
        expected.size() <= MAXDWORD &&
        (expected.empty() ||
         (ReadFile(file, actual.data(), static_cast<DWORD>(actual.size()),
                   &read, nullptr) != FALSE &&
          read == actual.size())) &&
        actual == expected;
    CloseHandle(file);
    return ok;
}

struct MountPointReparseBuffer {
    ULONG reparse_tag = 0;
    USHORT reparse_data_length = 0;
    USHORT reserved = 0;
    USHORT substitute_name_offset = 0;
    USHORT substitute_name_length = 0;
    USHORT print_name_offset = 0;
    USHORT print_name_length = 0;
    wchar_t path_buffer[1]{};
};
static_assert(offsetof(MountPointReparseBuffer, path_buffer) == 16);

// A directory link that leads out of the mount: a junction on Windows.
inline bool CreateDirectoryLink(const std::wstring& link,
                                const std::wstring& target) {
    if (!CreateDirectoryW(link.c_str(), nullptr)) return false;
    HANDLE handle = CreateFileW(
        link.c_str(), GENERIC_WRITE, 0, nullptr, OPEN_EXISTING,
        FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, nullptr);
    if (handle == INVALID_HANDLE_VALUE) {
        RemoveDirectoryW(link.c_str());
        return false;
    }
    const std::wstring substitute_name = L"\\??\\" + target;
    const std::size_t substitute_bytes =
        substitute_name.size() * sizeof(wchar_t);
    const std::size_t print_bytes = target.size() * sizeof(wchar_t);
    const std::size_t path_bytes = substitute_bytes + sizeof(wchar_t) +
                                   print_bytes + sizeof(wchar_t);
    constexpr std::size_t kMountPointFieldsSize = sizeof(USHORT) * 4;
    if (path_bytes >
        (std::numeric_limits<USHORT>::max)() - kMountPointFieldsSize) {
        CloseHandle(handle);
        RemoveDirectoryW(link.c_str());
        return false;
    }
    const std::size_t header_size =
        offsetof(MountPointReparseBuffer, path_buffer);
    std::vector<std::uint8_t> buffer(header_size + path_bytes);
    auto* reparse =
        reinterpret_cast<MountPointReparseBuffer*>(buffer.data());
    reparse->reparse_tag = IO_REPARSE_TAG_MOUNT_POINT;
    reparse->reparse_data_length =
        static_cast<USHORT>(kMountPointFieldsSize + path_bytes);
    reparse->substitute_name_length = static_cast<USHORT>(substitute_bytes);
    reparse->print_name_offset =
        static_cast<USHORT>(substitute_bytes + sizeof(wchar_t));
    reparse->print_name_length = static_cast<USHORT>(print_bytes);
    std::memcpy(reparse->path_buffer, substitute_name.c_str(),
                substitute_bytes + sizeof(wchar_t));
    std::memcpy(reinterpret_cast<std::uint8_t*>(reparse->path_buffer) +
                    reparse->print_name_offset,
                target.c_str(), print_bytes + sizeof(wchar_t));
    DWORD returned = 0;
    const bool created =
        buffer.size() <= MAXDWORD &&
        DeviceIoControl(handle, FSCTL_SET_REPARSE_POINT, buffer.data(),
                        static_cast<DWORD>(buffer.size()), nullptr, 0,
                        &returned, nullptr) != FALSE;
    CloseHandle(handle);
    if (!created) RemoveDirectoryW(link.c_str());
    return created;
}

inline std::optional<std::wstring> TemporaryFixturePath() {
    std::array<wchar_t, MAX_PATH + 1> directory{};
    const DWORD length = GetTempPathW(static_cast<DWORD>(directory.size()),
                                      directory.data());
    if (length == 0 || length >= directory.size()) return std::nullopt;
    std::array<wchar_t, MAX_PATH + 1> path{};
    if (GetTempFileNameW(directory.data(), L"iso", 0, path.data()) == 0)
        return std::nullopt;
    return std::wstring(path.data());
}

inline bool RemoveFile(const std::wstring& path) {
    return DeleteFileW(path.c_str()) != FALSE;
}
inline bool RemoveFolder(const std::wstring& path) {
    return RemoveDirectoryW(path.c_str()) != FALSE;
}
inline bool MakeDirectory(const std::wstring& path) {
    return CreateDirectoryW(path.c_str(), nullptr) != FALSE;
}
inline bool Exists(const std::wstring& path) {
    return GetFileAttributesW(path.c_str()) != INVALID_FILE_ATTRIBUTES;
}

// Open kernel handles of this process, to catch per-thread handle leaks.
inline bool OpenHandleCount(std::uint32_t* count) {
    DWORD value = 0;
    if (!GetProcessHandleCount(GetCurrentProcess(), &value)) return false;
    *count = value;
    return true;
}

inline bool HostLocalTime(std::int64_t unix_seconds, LocalTime* out) {
    ULARGE_INTEGER ticks{};
    ticks.QuadPart = 116444736000000000ULL +
                     static_cast<std::uint64_t>(unix_seconds) * 10000000ULL;
    FILETIME file{};
    file.dwLowDateTime = ticks.LowPart;
    file.dwHighDateTime = ticks.HighPart;
    SYSTEMTIME utc{};
    SYSTEMTIME local{};
    FILETIME local_file{};
    if (FileTimeToSystemTime(&file, &utc) == FALSE ||
        SystemTimeToTzSpecificLocalTimeEx(nullptr, &utc, &local) == FALSE ||
        SystemTimeToFileTime(&local, &local_file) == FALSE)
        return false;
    out->second = local.wSecond;
    out->minute = local.wMinute;
    out->hour = local.wHour;
    out->month_day = local.wDay;
    out->month = static_cast<int>(local.wMonth) - 1;
    out->year = static_cast<int>(local.wYear) - 1900;
    out->week_day = local.wDayOfWeek;
    out->utc_offset =
        (static_cast<std::int64_t>(
             static_cast<std::uint64_t>(local_file.dwHighDateTime) << 32 |
             local_file.dwLowDateTime) -
         static_cast<std::int64_t>(ticks.QuadPart)) /
        10000000LL;
    return true;
}

// The calling thread's host priority, and what Android nice 0 and 10 map to.
inline constexpr int kNormalPriority = THREAD_PRIORITY_NORMAL;
inline constexpr int kNice10Priority = THREAD_PRIORITY_LOWEST;
inline int ThreadPriorityNow() { return GetThreadPriority(GetCurrentThread()); }
inline bool RestoreThreadPriority(int value) {
    return SetThreadPriority(GetCurrentThread(), value) != FALSE;
}
// Whether `now` is what a request for `wanted` leaves behind.
inline bool PriorityIs(int now, int /*original*/, int wanted) {
    return now == wanted;
}

#else  // POSIX

inline std::string Utf8(const std::wstring& path) {
    return isomr::host::PathToUtf8(path);
}

inline bool WriteFixture(const std::wstring& path,
                         const std::vector<std::uint8_t>& bytes) {
    const int file = ::open(Utf8(path).c_str(),
                            O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (file < 0) return false;
    std::size_t done = 0;
    while (done < bytes.size()) {
        const ssize_t part =
            ::write(file, bytes.data() + done, bytes.size() - done);
        if (part <= 0) break;
        done += static_cast<std::size_t>(part);
    }
    return ::close(file) == 0 && done == bytes.size();
}

inline bool ReadFixture(const std::wstring& path,
                        const std::vector<std::uint8_t>& expected) {
    std::vector<std::uint8_t> actual;
    std::string error;
    return isomr::host::ReadWholeFile(Utf8(path), 1ULL << 32, &actual,
                                      &error) &&
           actual == expected;
}

// A directory link that leads out of the mount: a symbolic link here.
inline bool CreateDirectoryLink(const std::wstring& link,
                                const std::wstring& target) {
    return ::symlink(Utf8(target).c_str(), Utf8(link).c_str()) == 0;
}

inline std::optional<std::wstring> TemporaryFixturePath() {
    const char* base = std::getenv("TMPDIR");
    std::string path = std::string(base && *base ? base : "/tmp") +
                       "/armr-smoke-XXXXXX";
    const int file = ::mkstemp(path.data());
    if (file < 0) return std::nullopt;
    ::close(file);
    return isomr::host::PathFromUtf8(path);
}

inline bool RemoveFile(const std::wstring& path) {
    return ::unlink(Utf8(path).c_str()) == 0;
}
inline bool RemoveFolder(const std::wstring& path) {
    const std::string narrow = Utf8(path);
    struct stat info {};
    if (::lstat(narrow.c_str(), &info) == 0 && S_ISLNK(info.st_mode))
        return ::unlink(narrow.c_str()) == 0;
    return ::rmdir(narrow.c_str()) == 0;
}
inline bool MakeDirectory(const std::wstring& path) {
    return ::mkdir(Utf8(path).c_str(), 0700) == 0;
}
inline bool Exists(const std::wstring& path) {
    struct stat info {};
    return ::lstat(Utf8(path).c_str(), &info) == 0;
}

inline bool OpenHandleCount(std::uint32_t* count) {
    DIR* directory = ::opendir("/proc/self/fd");
    if (directory == nullptr) return false;
    std::uint32_t value = 0;
    while (::readdir(directory) != nullptr) ++value;
    ::closedir(directory);
    *count = value;
    return true;
}

inline bool HostLocalTime(std::int64_t unix_seconds, LocalTime* out) {
    const std::time_t value = static_cast<std::time_t>(unix_seconds);
    std::tm local{};
    if (::localtime_r(&value, &local) == nullptr) return false;
    out->second = local.tm_sec;
    out->minute = local.tm_min;
    out->hour = local.tm_hour;
    out->month_day = local.tm_mday;
    out->month = local.tm_mon;
    out->year = local.tm_year;
    out->week_day = local.tm_wday;
    out->utc_offset = local.tm_gmtoff;
    return true;
}

inline constexpr int kNormalPriority = 0;
inline constexpr int kNice10Priority = 10;
inline int ThreadPriorityNow() {
    return ::getpriority(PRIO_PROCESS,
                         static_cast<id_t>(::syscall(SYS_gettid)));
}
inline bool RestoreThreadPriority(int value) {
    return ::setpriority(PRIO_PROCESS,
                         static_cast<id_t>(::syscall(SYS_gettid)), value) == 0;
}
// Without privileges a thread cannot go back below the nice value that the
// test was started with.
inline bool PriorityIs(int now, int original, int wanted) {
    return now == wanted || (wanted < original && now == original);
}

#endif

// Independent native metadata oracle for a *read-only* guest mount. Preserve
// real Unix permissions instead of granting group/other read bits to a
// private 0700/0600 scratch directory/file just to satisfy a fixture.
inline std::optional<std::uint32_t> ExpectedReadOnlyMode(const std::wstring& path) {
#ifdef _WIN32
    const auto attrs = GetFileAttributesW(path.c_str());
    if (attrs == INVALID_FILE_ATTRIBUTES) return std::nullopt;
    return (attrs & FILE_ATTRIBUTE_DIRECTORY) ? 0040555U : 0100444U;
#else
    struct stat info{};
    if (::stat(Utf8(path).c_str(), &info) != 0) return std::nullopt;
    return static_cast<std::uint32_t>(info.st_mode) & ~0222U;
#endif
}

}  // namespace smoke
