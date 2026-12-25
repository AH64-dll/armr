// POSIX (Linux) helpers for bionic_files.cpp. This file is included inside
// that file's anonymous namespace, in place of the Win32 helpers, so it sees
// the same constants. See docs/migration/LINUX-PORT.md (P2).
//
// Linux errno values are the bionic errno values the guest expects, so host
// errors pass through to the guest unchanged.
//
// A record's `void* handle` holds the file descriptor plus one: a null
// handle still means "no host file", and descriptor 0 (stdin) can be held.

void* HandleOf(int fd) {
    return reinterpret_cast<void*>(static_cast<std::intptr_t>(fd) + 1);
}

int FdOf(const void* handle) {
    return static_cast<int>(reinterpret_cast<std::intptr_t>(handle) - 1);
}

void CloseHostHandle(void* handle) {
    if (handle != nullptr) (void)close(FdOf(handle));
}

// Strict UTF-8: no overlong forms, no surrogates, nothing past U+10FFFF.
// MultiByteToWideChar(MB_ERR_INVALID_CHARS) rejects the same inputs.
bool IsValidUtf8(std::string_view text) {
    std::size_t index = 0;
    while (index < text.size()) {
        const auto lead = static_cast<unsigned char>(text[index]);
        if (lead < 0x80) {
            ++index;
            continue;
        }
        std::size_t length = 0;
        std::uint32_t code = 0;
        std::uint32_t minimum = 0;
        if ((lead & 0xE0U) == 0xC0U) {
            length = 2;
            code = lead & 0x1FU;
            minimum = 0x80;
        } else if ((lead & 0xF0U) == 0xE0U) {
            length = 3;
            code = lead & 0x0FU;
            minimum = 0x800;
        } else if ((lead & 0xF8U) == 0xF0U) {
            length = 4;
            code = lead & 0x07U;
            minimum = 0x10000;
        } else {
            return false;
        }
        if (text.size() - index < length) return false;
        for (std::size_t offset = 1; offset < length; ++offset) {
            const auto next =
                static_cast<unsigned char>(text[index + offset]);
            if ((next & 0xC0U) != 0x80U) return false;
            code = (code << 6U) | (next & 0x3FU);
        }
        if (code < minimum || code > 0x10FFFF ||
            (code >= 0xD800 && code <= 0xDFFF))
            return false;
        index += length;
    }
    return true;
}

// Absolute, lexically normal path without a trailing separator, like
// GetFullPathNameW. Symbolic links are left for FinalPath to resolve.
std::optional<std::wstring> FullPath(const std::wstring& path) {
    std::error_code error;
    const std::filesystem::path absolute = std::filesystem::absolute(
        std::filesystem::path(host::PathToUtf8(path)), error);
    if (error) return std::nullopt;
    std::string normal = absolute.lexically_normal().string();
    while (normal.size() > 1 && normal.back() == '/') normal.pop_back();
    return host::PathFromUtf8(normal);
}

// The path the kernel holds for an open descriptor, with every symbolic
// link resolved, like GetFinalPathNameByHandleW. Pipes and sockets have no
// path and return nothing.
std::optional<std::wstring> FinalPath(void* handle) {
    if (handle == nullptr) return std::nullopt;
    char link[64];
    std::snprintf(link, sizeof(link), "/proc/self/fd/%d", FdOf(handle));
    std::string buffer(512, '\0');
    for (;;) {
        const ssize_t length = readlink(link, buffer.data(), buffer.size());
        if (length < 0) return std::nullopt;
        if (static_cast<std::size_t>(length) < buffer.size()) {
            buffer.resize(static_cast<std::size_t>(length));
            break;
        }
        if (buffer.size() >= (1U << 16U)) return std::nullopt;
        buffer.resize(buffer.size() * 2);
    }
    if (buffer.empty() || buffer.front() != '/') return std::nullopt;
    while (buffer.size() > 1 && buffer.back() == '/') buffer.pop_back();
    return host::PathFromUtf8(buffer);
}

// Linux paths are case-sensitive, so the prefix match is exact.
bool HasPathPrefix(std::wstring_view path, std::wstring_view root) {
    if (root == L"/") return !path.empty() && path.front() == L'/';
    if (path.size() < root.size() ||
        path.compare(0, root.size(), root) != 0)
        return false;
    return path.size() == root.size() || path[root.size()] == L'/';
}

// Opens a path for metadata only (O_PATH), like CreateFileW with
// FILE_READ_ATTRIBUTES and FILE_FLAG_BACKUP_SEMANTICS: works for files and
// directories alike. Returns null and sets *error on failure.
void* OpenPathHandle(const std::wstring& host_path, bool no_follow,
                     int* error) {
    const int fd = open(host::PathToUtf8(host_path).c_str(),
                        O_PATH | O_CLOEXEC | (no_follow ? O_NOFOLLOW : 0));
    if (fd < 0) {
        if (error != nullptr) *error = errno;
        return nullptr;
    }
    return HandleOf(fd);
}

bool HandleStaysUnder(void* handle, const std::wstring& final_root) {
    const std::optional<std::wstring> final = FinalPath(handle);
    return final && HasPathPrefix(*final, final_root);
}

// The open(2) the guest asked for, with the same containment checks as the
// Windows path: a created file is made relative to a parent directory that
// was checked to sit under the mount, and every opened file is checked
// again by its final path. Directories are refused (EACCES), as on Windows.
void* OpenHostFile(const std::wstring& host_path,
                   const std::wstring& final_root, bool readable,
                   bool writable, bool create, bool exclusive, bool truncate,
                   bool no_follow, int* error) {
    const int access = readable && writable ? O_RDWR
                       : writable           ? O_WRONLY
                                            : O_RDONLY;
    const int follow = no_follow ? O_NOFOLLOW : 0;
    int fd = -1;
    if (create) {
        const std::size_t separator = host_path.find_last_of(L'/');
        if (separator == std::wstring::npos) {
            *error = kAccessDenied;
            return nullptr;
        }
        const std::wstring parent_path =
            separator == 0 ? std::wstring(L"/")
                           : host_path.substr(0, separator);
        const std::string file_name =
            host::PathToUtf8(host_path.substr(separator + 1));
        const int parent = open(host::PathToUtf8(parent_path).c_str(),
                                O_PATH | O_DIRECTORY | O_CLOEXEC);
        if (parent < 0) {
            *error = errno;
            return nullptr;
        }
        if (!HandleStaysUnder(HandleOf(parent), final_root)) {
            (void)close(parent);
            *error = kAccessDenied;
            return nullptr;
        }
        // Mode 0666 (less the umask): Windows ignores the guest's mode too,
        // and chmod handles read-only files separately.
        fd = openat(parent, file_name.c_str(),
                    access | O_CREAT | (exclusive ? O_EXCL : 0) | follow |
                        O_CLOEXEC,
                    0666);
        const int open_error = errno;
        (void)close(parent);
        if (fd < 0) {
            *error = open_error == EISDIR ? kAccessDenied : open_error;
            return nullptr;
        }
    } else {
        fd = open(host::PathToUtf8(host_path).c_str(),
                  access | follow | O_CLOEXEC);
        if (fd < 0) {
            *error = errno == EISDIR ? kAccessDenied : errno;
            return nullptr;
        }
    }
    struct stat information{};
    if (fstat(fd, &information) != 0) {
        *error = errno;
        (void)close(fd);
        return nullptr;
    }
    if (S_ISDIR(information.st_mode)) {
        (void)close(fd);
        *error = kAccessDenied;
        return nullptr;
    }
    if (!HandleStaysUnder(HandleOf(fd), final_root)) {
        (void)close(fd);
        *error = kAccessDenied;
        return nullptr;
    }
    if (truncate && ftruncate(fd, 0) != 0) {
        *error = errno;
        (void)close(fd);
        return nullptr;
    }
    return HandleOf(fd);
}

// One read(2), retried on EINTR; short reads are returned as they are, like
// ReadFile. Returns 0 or an errno value.
int ReadHost(void* handle, void* buffer, std::size_t size,
             std::size_t* moved) {
    *moved = 0;
    for (;;) {
        const ssize_t result = read(FdOf(handle), buffer, size);
        if (result >= 0) {
            *moved = static_cast<std::size_t>(result);
            return 0;
        }
        if (errno != EINTR) return errno;
    }
}

// Writes the whole buffer, like WriteFile on a file. Returns 0 or an errno
// value; *moved counts what reached the file before a failure.
int WriteHost(void* handle, const void* buffer, std::size_t size,
              std::size_t* moved) {
    *moved = 0;
    const auto* bytes = static_cast<const std::uint8_t*>(buffer);
    while (*moved < size) {
        const ssize_t result =
            write(FdOf(handle), bytes + *moved, size - *moved);
        if (result < 0) {
            if (errno == EINTR) continue;
            if (*moved != 0) return 0;
            return errno;
        }
        if (result == 0) break;
        *moved += static_cast<std::size_t>(result);
    }
    return 0;
}

void StatTimeToUnix(const struct timespec& input, std::int64_t* seconds,
                    std::uint64_t* nanoseconds) {
    if (input.tv_sec < 0) {
        *seconds = 0;
        *nanoseconds = 0;
        return;
    }
    *seconds = static_cast<std::int64_t>(input.tv_sec);
    *nanoseconds = static_cast<std::uint64_t>(input.tv_nsec);
}
