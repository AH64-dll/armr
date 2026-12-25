// POSIX (Linux) versions of the BionicFileSystem members whose Windows
// bodies are Win32 through and through. Included near the end of
// bionic_files.cpp inside namespace isomr, so the helpers from
// bionic_files_posix_helpers.inc are in scope. Each member keeps the
// checks, the order and the guest-visible errors of its Windows version;
// where Linux can answer more truthfully (the real file-system magic, real
// inode counts) it does. See docs/migration/LINUX-PORT.md (P2).

BionicFileSystem::FileRecord::~FileRecord() {
    if (!borrowed && handle != nullptr) CloseHostHandle(handle);
}

BionicFileSystem::DirectoryRecord::~DirectoryRecord() {
    if (handle != nullptr) CloseHostHandle(handle);
}

BionicFileSystem::BionicFileSystem(
    GuestHeap* heap, GuestAddressSpace* address_space,
    BionicThreadState* thread_state,
    std::vector<BionicFileMount> mounts, std::string current_directory,
    std::size_t maximum_transfer, std::size_t maximum_path)
    : heap_(heap), address_space_(address_space), thread_state_(thread_state),
      maximum_transfer_(maximum_transfer), maximum_path_(maximum_path) {
    for (BionicFileMount& candidate : mounts) {
        while (candidate.guest_prefix.size() > 1 &&
               candidate.guest_prefix.back() == '/')
            candidate.guest_prefix.pop_back();
        if (candidate.guest_prefix.empty() ||
            candidate.guest_prefix.front() != '/' ||
            candidate.guest_prefix.find('\\') != std::string::npos ||
            candidate.guest_prefix.find("..") != std::string::npos)
            continue;
        const std::optional<std::wstring> full = FullPath(candidate.host_root);
        if (!full) continue;
        const int root = open(host::PathToUtf8(*full).c_str(),
                              O_PATH | O_DIRECTORY | O_CLOEXEC);
        if (root < 0) continue;
        const std::optional<std::wstring> final = FinalPath(HandleOf(root));
        (void)close(root);
        if (!final) continue;
        mounts_.push_back({std::move(candidate.guest_prefix), *full, *final,
                           candidate.writable});
    }
    std::sort(mounts_.begin(), mounts_.end(),
              [](const Mount& left, const Mount& right) {
                  return left.guest_prefix.size() >
                         right.guest_prefix.size();
              });
    while (current_directory.size() > 1 && current_directory.back() == '/')
        current_directory.pop_back();
    if (!current_directory.empty()) {
        const auto configured_mount = std::find_if(
            mounts_.begin(), mounts_.end(),
            [&current_directory](const Mount& mount) {
                return mount.guest_prefix == current_directory;
            });
        configuration_valid_ = configured_mount != mounts_.end();
        if (configuration_valid_)
            current_directory_ = configured_mount->guest_prefix;
    } else {
        const auto app_mount = std::find_if(
            mounts_.begin(), mounts_.end(), [](const Mount& mount) {
                return mount.guest_prefix == "/app";
            });
        if (app_mount != mounts_.end())
            current_directory_ = app_mount->guest_prefix;
        else if (!mounts_.empty())
            current_directory_ = mounts_.front().guest_prefix;
    }
    // Guest stdin/stdout/stderr borrow the host's descriptors 0, 1 and 2;
    // closing the guest descriptor must not close the host's.
    const auto install_standard = [this](int descriptor, bool readable,
                                         bool writable) {
        if (fcntl(descriptor, F_GETFD) == -1) return;
        auto file = std::make_shared<FileRecord>();
        file->kind = FileRecord::Kind::HostFile;
        file->handle = HandleOf(descriptor);
        file->readable = readable;
        file->writable = writable;
        file->borrowed = true;
        files_.emplace(descriptor, std::move(file));
    };
    install_standard(0, true, false);
    install_standard(1, false, true);
    install_standard(2, false, true);
    if (next_descriptor_ < 3) next_descriptor_ = 3;
}

int BionicFileSystem::Access(std::uint64_t path_address, int mode) {
    if ((mode & ~4) != 0) {
        SetErrno(kAccessDenied);
        return -1;
    }
    std::string guest_path;
    if (!ReadGuestPath(path_address, &guest_path)) return -1;
    if (guest_path == kSystemRandomPath) return 0;
    if (VirtualFileContent(guest_path)) return 0;
    std::wstring host_path;
    std::wstring final_root;
    if (!ResolvePath(path_address, &host_path, &final_root)) return -1;
    int open_error = 0;
    void* const handle = OpenPathHandle(host_path, false, &open_error);
    if (handle == nullptr) {
        if (open_error == kNoEntry)
            LogFileMiss("access", guest_path, host_path);
        SetErrno(open_error);
        return -1;
    }
    const bool valid = ValidateOpenedPath(handle, final_root);
    CloseHostHandle(handle);
    return valid ? 0 : -1;
}

bool BionicFileSystem::ReadStat(void* handle, BionicStat64* output) {
    if (handle == nullptr || output == nullptr) {
        SetErrno(kInvalid);
        return false;
    }
    struct stat information{};
    if (fstat(FdOf(handle), &information) != 0) {
        SetErrno(errno);
        return false;
    }
    if (information.st_size < 0) {
        SetErrno(kOverflow);
        return false;
    }
    const auto unsigned_size = static_cast<std::uint64_t>(information.st_size);
    BionicStat64 value{};
    value.device = static_cast<std::uint64_t>(information.st_dev);
    value.inode = static_cast<std::uint64_t>(information.st_ino);
    // Same normalized modes as Windows: the guest sees a uniform owner.
    value.mode = S_ISLNK(information.st_mode)   ? kSymbolicLinkMode
                 : S_ISDIR(information.st_mode) ? kDirectoryMode
                                                : kRegularMode;
    value.link_count = static_cast<std::uint32_t>(information.st_nlink);
    value.size = information.st_size;
    value.block_size = 4096;
    value.block_count = static_cast<std::int64_t>(
        unsigned_size / 512ULL + (unsigned_size % 512ULL != 0 ? 1 : 0));
    StatTimeToUnix(information.st_atim, &value.access_seconds,
                   &value.access_nanoseconds);
    StatTimeToUnix(information.st_mtim, &value.modification_seconds,
                   &value.modification_nanoseconds);
    StatTimeToUnix(information.st_ctim, &value.change_seconds,
                   &value.change_nanoseconds);
    *output = value;
    return true;
}

int BionicFileSystem::Stat(std::uint64_t path_address,
                           std::uint64_t output_address) {
    std::string guest_path;
    if (!ReadGuestPath(path_address, &guest_path)) return -1;
    if (guest_path == kSystemRandomPath)
        return WriteSystemRandomStat(output_address);
    if (const std::optional<std::string> virtual_content =
            VirtualFileContent(guest_path)) {
        FileRecord record{};
        record.content = *virtual_content;
        return WriteVirtualTextStat(record, output_address);
    }
    std::wstring host_path;
    std::wstring final_root;
    if (!ResolvePath(path_address, &host_path, &final_root)) return -1;
    int open_error = 0;
    void* const handle = OpenPathHandle(host_path, false, &open_error);
    if (handle == nullptr) {
        if (open_error == kNoEntry)
            LogFileMiss("stat", guest_path, host_path);
        SetErrno(open_error);
        return -1;
    }
    if (!ValidateOpenedPath(handle, final_root)) {
        CloseHostHandle(handle);
        return -1;
    }
    const int result = WriteStat(handle, output_address);
    CloseHostHandle(handle);
    return result;
}

int BionicFileSystem::Lstat(std::uint64_t path_address,
                            std::uint64_t output_address) {
    std::string guest_path;
    if (!ReadGuestPath(path_address, &guest_path)) return -1;
    if (guest_path == kSystemRandomPath)
        return WriteSystemRandomStat(output_address);
    if (const std::optional<std::string> virtual_content =
            VirtualFileContent(guest_path)) {
        FileRecord record{};
        record.content = *virtual_content;
        return WriteVirtualTextStat(record, output_address);
    }
    std::wstring host_path;
    std::wstring final_root;
    if (!ResolvePath(path_address, &host_path, &final_root)) return -1;
    int open_error = 0;
    // O_PATH | O_NOFOLLOW opens the link itself; fstat then describes it.
    void* const handle = OpenPathHandle(host_path, true, &open_error);
    if (handle == nullptr) {
        SetErrno(open_error);
        return -1;
    }
    if (!ValidateOpenedPath(handle, final_root)) {
        CloseHostHandle(handle);
        return -1;
    }
    const int result = WriteStat(handle, output_address);
    CloseHostHandle(handle);
    return result;
}

bool BionicFileSystem::QueryVolumeSpace(const std::wstring& opened_final_path,
                                        bool mount_writable,
                                        VolumeSpace* output) {
    const std::string path = host::PathToUtf8(opened_final_path);
    struct statvfs volume{};
    if (statvfs(path.c_str(), &volume) != 0) {
        SetErrno(errno);
        return false;
    }
    struct statfs file_system{};
    if (statfs(path.c_str(), &file_system) != 0) {
        SetErrno(errno);
        return false;
    }
    const std::uint64_t block_size =
        volume.f_frsize != 0 ? volume.f_frsize : volume.f_bsize;
    if (block_size == 0) {
        SetErrno(kInvalid);
        return false;
    }
    output->file_system_type =
        static_cast<std::uint32_t>(file_system.f_type);
    output->block_size = block_size;
    output->block_count = volume.f_blocks;
    output->free_block_count = volume.f_bfree;
    output->available_block_count = volume.f_bavail;
    output->file_count = volume.f_files;
    output->free_file_count = volume.f_ffree;
    output->file_system_id = static_cast<std::int32_t>(volume.f_fsid);
    output->maximum_name_length = volume.f_namemax;
    output->read_only =
        !mount_writable || (volume.f_flag & ST_RDONLY) != 0;
    return true;
}

int BionicFileSystem::MakeDirectory(std::uint64_t path_address,
                                    std::uint64_t mode) {
    if ((mode & ~0777ULL) != 0) {
        SetErrno(kInvalid);
        return -1;
    }
    {
        std::string mkdir_guest;
        if (ReadGuestPath(path_address, &mkdir_guest))
            LogFileOp("mkdir", mkdir_guest);
    }
    std::wstring host_path;
    std::wstring final_root;
    bool writable = false;
    bool mount_root = false;
    if (!ResolvePath(path_address, &host_path, &final_root, &writable,
                     &mount_root))
        return -1;
    if (!writable) {
        SetErrno(kAccessDenied);
        return -1;
    }
    if (mount_root) {
        SetErrno(kExists);
        return -1;
    }
    const std::size_t separator = host_path.find_last_of(L'/');
    if (separator == std::wstring::npos) {
        SetErrno(kAccessDenied);
        return -1;
    }
    const std::wstring parent_path =
        separator == 0 ? std::wstring(L"/") : host_path.substr(0, separator);
    const std::string name = host::PathToUtf8(host_path.substr(separator + 1));
    const int parent = open(host::PathToUtf8(parent_path).c_str(),
                            O_PATH | O_DIRECTORY | O_CLOEXEC);
    if (parent < 0) {
        SetErrno(errno);
        return -1;
    }
    if (!ValidateOpenedPath(HandleOf(parent), final_root)) {
        (void)close(parent);
        return -1;
    }
    // Relative to the checked parent, so a swapped parent cannot redirect
    // the new directory outside the mount. Mode 0777 less the umask, as
    // Windows ignores the guest's mode.
    if (mkdirat(parent, name.c_str(), 0777) != 0) {
        const int make_error = errno;
        (void)close(parent);
        SetErrno(make_error);
        return -1;
    }
    const int created = openat(parent, name.c_str(),
                               O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
    const int created_error = errno;
    (void)close(parent);
    if (created < 0) {
        SetErrno(created_error);
        return -1;
    }
    const bool created_valid =
        ValidateOpenedPath(HandleOf(created), final_root);
    (void)close(created);
    return created_valid ? 0 : -1;
}

namespace {
// Windows maps the guest's write bits onto the read-only attribute; Linux
// does the same with the owner's write bit so both hosts agree on what the
// guest can write afterwards.
mode_t WriteBitsLikeWindows(mode_t current, std::uint64_t requested) {
    const mode_t permissions = current & 07777;
    return (requested & 0222) != 0 ? (permissions | S_IWUSR)
                                   : (permissions & ~mode_t{0222});
}
}  // namespace

int BionicFileSystem::Chmod(std::uint64_t path_address, std::uint64_t mode) {
    std::wstring host_path;
    std::wstring final_root;
    bool writable = false;
    if (!ResolvePath(path_address, &host_path, &final_root, &writable))
        return -1;
    if (!writable) {
        SetErrno(kReadOnlyFileSystem);
        return -1;
    }
    const std::string path = host::PathToUtf8(host_path);
    struct stat information{};
    if (stat(path.c_str(), &information) != 0) {
        SetErrno(errno);
        return -1;
    }
    if (S_ISDIR(information.st_mode)) return 0;
    if (chmod(path.c_str(),
              WriteBitsLikeWindows(information.st_mode, mode)) != 0) {
        SetErrno(errno);
        return -1;
    }
    return 0;
}

int BionicFileSystem::Fchmod(int descriptor, std::uint64_t mode) {
    std::shared_ptr<FileRecord> file = Find(descriptor);
    if (file == nullptr || file->handle == nullptr) {
        SetErrno(kBadDescriptor);
        return -1;
    }
    struct stat information{};
    if (fstat(FdOf(file->handle), &information) != 0) {
        SetErrno(errno);
        return -1;
    }
    if (S_ISDIR(information.st_mode)) return 0;
    if (fchmod(FdOf(file->handle),
               WriteBitsLikeWindows(information.st_mode, mode)) != 0) {
        SetErrno(errno);
        return -1;
    }
    return 0;
}

namespace {
// Bionic's timespec pair has the Linux layout and the Linux UTIME_NOW and
// UTIME_OMIT values, so it passes to the kernel as it is.
bool ReadGuestTimes(GuestAddressSpace* address_space,
                    std::uint64_t times_address, struct timespec times[2],
                    bool* now) {
    *now = times_address == 0;
    if (*now) return true;
    std::int64_t raw[4]{};
    if (address_space == nullptr ||
        !address_space->Read(times_address, raw, sizeof(raw)))
        return false;
    times[0].tv_sec = static_cast<time_t>(raw[0]);
    times[0].tv_nsec = static_cast<long>(raw[1]);
    times[1].tv_sec = static_cast<time_t>(raw[2]);
    times[1].tv_nsec = static_cast<long>(raw[3]);
    return true;
}
}  // namespace

int BionicFileSystem::Futimens(int descriptor, std::uint64_t times_address) {
    std::shared_ptr<FileRecord> file = Find(descriptor);
    if (file == nullptr || file->handle == nullptr) {
        SetErrno(kBadDescriptor);
        return -1;
    }
    struct timespec times[2]{};
    bool now = false;
    if (!ReadGuestTimes(address_space_, times_address, times, &now)) {
        SetErrno(kBadAddress);
        return -1;
    }
    if (futimens(FdOf(file->handle), now ? nullptr : times) != 0) {
        SetErrno(errno);
        return -1;
    }
    return 0;
}

int BionicFileSystem::Utimensat(int dir_fd, std::uint64_t path_address,
                                std::uint64_t times_address,
                                std::uint64_t) {
    (void)dir_fd;
    std::wstring host_path;
    std::wstring final_root;
    bool writable = false;
    if (!ResolvePath(path_address, &host_path, &final_root, &writable))
        return -1;
    if (!writable) {
        SetErrno(kReadOnlyFileSystem);
        return -1;
    }
    struct timespec times[2]{};
    bool now = false;
    if (!ReadGuestTimes(address_space_, times_address, times, &now)) {
        SetErrno(kBadAddress);
        return -1;
    }
    if (utimensat(AT_FDCWD, host::PathToUtf8(host_path).c_str(),
                  now ? nullptr : times, 0) != 0) {
        SetErrno(errno);
        return -1;
    }
    return 0;
}

int BionicFileSystem::Pipe(std::uint64_t output_address) {
    if (heap_ == nullptr) {
        SetErrno(kBadAddress);
        return -1;
    }
    int ends[2] = {-1, -1};
    if (pipe2(ends, O_CLOEXEC) != 0) {
        SetErrno(errno);
        return -1;
    }
    auto read_file = std::make_shared<FileRecord>();
    read_file->kind = FileRecord::Kind::HostFile;
    read_file->handle = HandleOf(ends[0]);
    read_file->readable = true;
    read_file->writable = false;
    const int read_descriptor = InsertFile(std::move(read_file));
    if (read_descriptor < 0) {
        (void)close(ends[1]);
        SetErrno(kTooManyFiles);
        return -1;
    }
    auto write_file = std::make_shared<FileRecord>();
    write_file->kind = FileRecord::Kind::HostFile;
    write_file->handle = HandleOf(ends[1]);
    write_file->readable = false;
    write_file->writable = true;
    const int write_descriptor = InsertFile(std::move(write_file));
    if (write_descriptor < 0) {
        Close(read_descriptor);
        SetErrno(kTooManyFiles);
        return -1;
    }
    const std::int32_t pair[2] = {read_descriptor, write_descriptor};
    if (!address_space_->Write(output_address, pair, sizeof(pair))) {
        Close(read_descriptor);
        Close(write_descriptor);
        SetErrno(kBadAddress);
        return -1;
    }
    return 0;
}

int BionicFileSystem::Symlink(std::uint64_t target_address,
                              std::uint64_t link_address) {
    if (heap_ == nullptr) {
        SetErrno(kBadAddress);
        return -1;
    }
    std::string target_guest;
    std::string link_guest;
    const bool traced = ReadGuestPath(target_address, &target_guest) &&
                        ReadGuestPath(link_address, &link_guest);
    if (traced) LogFileOp("symlink", target_guest + " -> " + link_guest);
    std::wstring target_host;
    std::wstring target_root;
    if (!ResolvePath(target_address, &target_host, &target_root)) return -1;
    std::wstring link_host;
    std::wstring link_root;
    bool link_writable = false;
    if (!ResolvePath(link_address, &link_host, &link_root, &link_writable))
        return -1;
    if (!link_writable) {
        SetErrno(kReadOnlyFileSystem);
        return -1;
    }
    const std::string target = host::PathToUtf8(target_host);
    struct stat information{};
    if (stat(target.c_str(), &information) != 0) {
        SetErrno(kNoEntry);
        return -1;
    }
    // The link names the resolved host target, as on Windows, so it never
    // depends on where the guest's view of the mount happens to sit.
    if (symlink(target.c_str(), host::PathToUtf8(link_host).c_str()) != 0) {
        SetErrno(errno);
        return -1;
    }
    return 0;
}

std::uint64_t BionicFileSystem::OpenDirectory(
    std::uint64_t path_address) {
    if (heap_ == nullptr) {
        SetErrno(kBadAddress);
        return 0;
    }
    std::string dir_guest;
    if (ReadGuestPath(path_address, &dir_guest))
        LogFileOp("opendir", dir_guest);
    std::wstring host_path;
    std::wstring final_root;
    if (!ResolvePath(path_address, &host_path, &final_root)) return 0;
    const int fd = open(host::PathToUtf8(host_path).c_str(),
                        O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (fd < 0) {
        SetErrno(errno);
        return 0;
    }
    std::shared_ptr<DirectoryRecord> directory =
        std::make_shared<DirectoryRecord>();
    directory->handle = HandleOf(fd);
    if (!ValidateOpenedPath(directory->handle, final_root)) return 0;
    struct stat information{};
    if (fstat(fd, &information) != 0) {
        SetErrno(errno);
        return 0;
    }
    directory->entries.push_back(
        {static_cast<std::uint64_t>(information.st_ino),
         kDirectoryTypeDirectory, "."});
    directory->entries.push_back({0, kDirectoryTypeDirectory, ".."});

    // Read through a duplicate so closedir does not close the record's fd.
    const int listing_fd = fcntl(fd, F_DUPFD_CLOEXEC, 0);
    if (listing_fd < 0) {
        SetErrno(errno);
        return 0;
    }
    DIR* const listing = fdopendir(listing_fd);
    if (listing == nullptr) {
        const int open_error = errno;
        (void)close(listing_fd);
        SetErrno(open_error);
        return 0;
    }
    int list_error = 0;
    for (;;) {
        errno = 0;
        const dirent* entry = readdir(listing);
        if (entry == nullptr) {
            list_error = errno;
            break;
        }
        const std::string_view name(entry->d_name);
        if (name == "." || name == "..") continue;
        if (!IsValidUtf8(name)) {
            list_error = kIllegalByteSequence;
            break;
        }
        if (name.size() >= sizeof(BionicDirent64{}.name)) {
            list_error = kOverflow;
            break;
        }
        unsigned char kind = entry->d_type;
        if (kind == DT_UNKNOWN) {
            struct stat entry_information{};
            if (fstatat(fd, entry->d_name, &entry_information,
                        AT_SYMLINK_NOFOLLOW) == 0) {
                kind = S_ISLNK(entry_information.st_mode)   ? DT_LNK
                       : S_ISDIR(entry_information.st_mode) ? DT_DIR
                                                            : DT_REG;
            }
        }
        // Same three kinds as Windows reports.
        const std::uint8_t type = kind == DT_LNK   ? kDirectoryTypeLink
                                  : kind == DT_DIR ? kDirectoryTypeDirectory
                                                   : kDirectoryTypeRegular;
        directory->entries.push_back(
            {static_cast<std::uint64_t>(entry->d_ino), type,
             std::string(name)});
    }
    (void)closedir(listing);
    if (list_error != 0) {
        SetErrno(list_error);
        return 0;
    }

    std::sort(directory->entries.begin() + 2, directory->entries.end(),
              [](const DirectoryEntry& left, const DirectoryEntry& right) {
                  return left.name < right.name;
              });
    directory->handle_address = heap_->Callocate(
        1, sizeof(std::uint64_t) + sizeof(BionicDirent64));
    if (directory->handle_address == 0) {
        SetErrno(kOutOfMemory);
        return 0;
    }
    directory->entry_address =
        directory->handle_address + sizeof(std::uint64_t);
    {
        const std::lock_guard lock(directories_mutex_);
        directories_.emplace(directory->handle_address, directory);
    }
    return directory->handle_address;
}

int BionicFileSystem::RemovePath(std::uint64_t path_address,
                                 bool allow_directory) {
    std::string remove_guest;
    if (ReadGuestPath(path_address, &remove_guest))
        LogFileOp(allow_directory ? "rmdir" : "unlink", remove_guest);
    std::wstring host_path;
    std::wstring final_root;
    bool writable = false;
    bool mount_root = false;
    if (!ResolvePath(path_address, &host_path, &final_root, &writable,
                     &mount_root))
        return -1;
    if (!writable || mount_root) {
        SetErrno(kAccessDenied);
        return -1;
    }
    // Remove relative to a checked parent and without following the last
    // component, which matches the Windows open with
    // FILE_FLAG_OPEN_REPARSE_POINT: a link is removed, never its target.
    const std::size_t separator = host_path.find_last_of(L'/');
    if (separator == std::wstring::npos) {
        SetErrno(kAccessDenied);
        return -1;
    }
    const std::wstring parent_path =
        separator == 0 ? std::wstring(L"/") : host_path.substr(0, separator);
    const std::string name = host::PathToUtf8(host_path.substr(separator + 1));
    const int parent = open(host::PathToUtf8(parent_path).c_str(),
                            O_PATH | O_DIRECTORY | O_CLOEXEC);
    if (parent < 0) {
        SetErrno(errno);
        return -1;
    }
    if (!ValidateOpenedPath(HandleOf(parent), final_root)) {
        (void)close(parent);
        return -1;
    }
    struct stat information{};
    if (fstatat(parent, name.c_str(), &information, AT_SYMLINK_NOFOLLOW) !=
        0) {
        const int stat_error = errno;
        (void)close(parent);
        SetErrno(stat_error);
        return -1;
    }
    const bool is_directory = S_ISDIR(information.st_mode);
    if (!allow_directory && is_directory) {
        (void)close(parent);
        SetErrno(kIsDirectory);
        return -1;
    }
    const int removed =
        unlinkat(parent, name.c_str(), is_directory ? AT_REMOVEDIR : 0);
    const int remove_error = errno;
    (void)close(parent);
    if (removed != 0) {
        SetErrno(remove_error);
        return -1;
    }
    return 0;
}
