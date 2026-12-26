#pragma once

#include "rust_modules.h"
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

namespace isomr {

class Aarch64ImportRegistry;
class BionicThreadState;
class GuestAddressSpace;
class GuestHeap;

struct BionicFileMount {
    std::string guest_prefix;
    std::wstring host_root;
    bool writable = false;
};

struct BionicStat64 {
    std::uint64_t device = 0;
    std::uint64_t inode = 0;
    std::uint32_t mode = 0;
    std::uint32_t link_count = 0;
    std::uint32_t user_id = 0;
    std::uint32_t group_id = 0;
    std::uint64_t special_device = 0;
    std::uint64_t padding1 = 0;
    std::int64_t size = 0;
    std::int32_t block_size = 0;
    std::int32_t padding2 = 0;
    std::int64_t block_count = 0;
    std::int64_t access_seconds = 0;
    std::uint64_t access_nanoseconds = 0;
    std::int64_t modification_seconds = 0;
    std::uint64_t modification_nanoseconds = 0;
    std::int64_t change_seconds = 0;
    std::uint64_t change_nanoseconds = 0;
    std::uint32_t unused4 = 0;
    std::uint32_t unused5 = 0;
};

static_assert(sizeof(BionicStat64) == 128);
static_assert(offsetof(BionicStat64, mode) == 16);
static_assert(offsetof(BionicStat64, size) == 48);
static_assert(offsetof(BionicStat64, block_count) == 64);
static_assert(offsetof(BionicStat64, modification_seconds) == 88);
static_assert(offsetof(BionicStat64, unused4) == 120);

struct BionicStatFs64 {
    std::uint64_t file_system_type = 0;
    std::uint64_t block_size = 0;
    std::uint64_t block_count = 0;
    std::uint64_t free_block_count = 0;
    std::uint64_t available_block_count = 0;
    std::uint64_t file_count = 0;
    std::uint64_t free_file_count = 0;
    std::int32_t file_system_id[2]{};
    std::uint64_t maximum_name_length = 0;
    std::uint64_t fragment_size = 0;
    std::uint64_t flags = 0;
    std::uint64_t spare[4]{};
};

static_assert(sizeof(BionicStatFs64) == 120);
static_assert(offsetof(BionicStatFs64, block_count) == 16);
static_assert(offsetof(BionicStatFs64, file_system_id) == 56);
static_assert(offsetof(BionicStatFs64, maximum_name_length) == 64);
static_assert(offsetof(BionicStatFs64, flags) == 80);
static_assert(offsetof(BionicStatFs64, spare) == 88);

// Bionic `struct statvfs` on AArch64. Unity's resource installer resolves
// `statvfs` via dlsym to check free space; returning -1 there makes it abort
// with "Not enough storage space to install required resources."
struct BionicStatVfs {
    std::uint64_t block_size = 0;        // f_bsize
    std::uint64_t fragment_size = 0;     // f_frsize
    std::uint64_t block_count = 0;       // f_blocks
    std::uint64_t free_block_count = 0;  // f_bfree
    std::uint64_t avail_block_count = 0; // f_bavail
    std::uint64_t file_count = 0;        // f_files
    std::uint64_t free_file_count = 0;   // f_ffree
    std::uint64_t avail_file_count = 0;  // f_favail
    std::uint64_t file_system_id = 0;    // f_fsid
    std::uint64_t flags = 0;             // f_flag (ST_RDONLY/ST_NOSUID/...)
    std::uint64_t maximum_name_length = 0;  // f_namemax
    std::int32_t spare[6]{};             // __f_spare (int[6])
};

static_assert(sizeof(BionicStatVfs) == 112);
static_assert(offsetof(BionicStatVfs, block_count) == 16);
static_assert(offsetof(BionicStatVfs, avail_block_count) == 32);
static_assert(offsetof(BionicStatVfs, file_system_id) == 64);
static_assert(offsetof(BionicStatVfs, flags) == 72);
static_assert(offsetof(BionicStatVfs, maximum_name_length) == 80);
static_assert(offsetof(BionicStatVfs, spare) == 88);

struct BionicFlock {
    std::int16_t type = 0;
    std::int16_t origin = 0;
    std::uint32_t padding = 0;
    std::int64_t start = 0;
    std::int64_t length = 0;
    std::int32_t process_id = 0;
    std::uint32_t padding2 = 0;
};

static_assert(sizeof(BionicFlock) == 32);
static_assert(offsetof(BionicFlock, type) == 0);
static_assert(offsetof(BionicFlock, origin) == 2);
static_assert(offsetof(BionicFlock, start) == 8);
static_assert(offsetof(BionicFlock, length) == 16);
static_assert(offsetof(BionicFlock, process_id) == 24);

struct BionicDirent64 {
    std::uint64_t inode = 0;
    std::int64_t offset = 0;
    std::uint16_t record_length = 0;
    std::uint8_t type = 0;
    char name[256]{};
};

static_assert(sizeof(BionicDirent64) == 280);
static_assert(offsetof(BionicDirent64, inode) == 0);
static_assert(offsetof(BionicDirent64, offset) == 8);
static_assert(offsetof(BionicDirent64, record_length) == 16);
static_assert(offsetof(BionicDirent64, type) == 18);
static_assert(offsetof(BionicDirent64, name) == 19);

class BionicFileSystem {
public:
    BionicFileSystem(GuestHeap* heap,
                     GuestAddressSpace* address_space,
                     BionicThreadState* thread_state,
                     std::vector<BionicFileMount> mounts,
                     std::string current_directory = {},
                     std::size_t maximum_transfer = 16U * 1024U * 1024U,
                     std::size_t maximum_path = 32767);
    ~BionicFileSystem();

    BionicFileSystem(const BionicFileSystem&) = delete;
    BionicFileSystem& operator=(const BionicFileSystem&) = delete;


    const ArmrFiles* get() const { return files_.get(); }
    bool configuration_valid() const { return valid_; }
    std::size_t mount_count() const { return info(0); }
    std::size_t open_file_count() const { return info(1); }
    std::size_t open_directory_count() const { return info(2); }
    std::uint64_t ServedContentCount() const { return info(3); }

    struct ProcessExitLockCleanup {
        std::size_t records = 0;
        std::size_t locks = 0;
    };
    bool ReleaseLocksForProcessExit(ProcessExitLockCleanup* cleanup,
                                    std::string* error);
    int Open(std::uint64_t path_address, std::uint64_t flags, std::uint64_t mode) {
        return static_cast<int>(Call("open", path_address, flags, mode));
    }
    int Close(int descriptor) {
        return static_cast<int>(Call("close", descriptor));
    }
    int Dup(int descriptor) {
        return static_cast<int>(Call("dup", descriptor));
    }
    int Dup3(int descriptor, int target, std::uint64_t flags) {
        return static_cast<int>(Call("dup3", descriptor, target, flags));
    }
    std::int64_t Read(int descriptor, std::uint64_t output_address, std::uint64_t size) {
        return static_cast<std::int64_t>(Call("read", descriptor, output_address, size));
    }
    std::int64_t Pread64(int descriptor, std::uint64_t output_address, std::uint64_t size, std::int64_t offset) {
        return static_cast<std::int64_t>(Call("pread64", descriptor, output_address, size, offset));
    }
    std::int64_t Write(int descriptor, std::uint64_t input_address, std::uint64_t size) {
        return static_cast<std::int64_t>(Call("write", descriptor, input_address, size));
    }
    std::int64_t Pwrite64(int descriptor, std::uint64_t input_address, std::uint64_t size, std::int64_t offset) {
        return static_cast<std::int64_t>(Call("pwrite", descriptor, input_address, size, offset));
    }
    int Truncate(int descriptor, std::int64_t size) {
        return static_cast<int>(Call("ftruncate", descriptor, size));
    }
    int Sync(int descriptor) {
        return static_cast<int>(Call("fsync", descriptor));
    }
    std::int64_t Lseek64(int descriptor, std::int64_t offset, int origin) {
        return static_cast<std::int64_t>(Call("lseek64", descriptor, offset, origin));
    }
    int FileControl(int descriptor, int command, std::uint64_t argument_address) {
        return static_cast<int>(Call("fcntl", descriptor, command, argument_address));
    }
    int Access(std::uint64_t path_address, int mode) {
        return static_cast<int>(Call("access", path_address, mode));
    }
    int Stat(std::uint64_t path_address, std::uint64_t output_address) {
        return static_cast<int>(Call("stat", path_address, output_address));
    }
    int Fstat(int descriptor, std::uint64_t output_address) {
        return static_cast<int>(Call("fstat", descriptor, output_address));
    }
    int StatVfs(std::uint64_t path_address, std::uint64_t output_address) {
        return static_cast<int>(Call("statvfs", path_address, output_address));
    }
    int MakeDirectory(std::uint64_t path_address, std::uint64_t mode) {
        return static_cast<int>(Call("mkdir", path_address, mode));
    }
    int Unlink(std::uint64_t path_address) {
        return static_cast<int>(Call("unlink", path_address));
    }
    int Pipe(std::uint64_t output_address) {
        return static_cast<int>(Call("pipe", output_address));
    }
    int Remove(std::uint64_t path_address) {
        return static_cast<int>(Call("remove", path_address));
    }
    int Rename(std::uint64_t old_address, std::uint64_t new_address) {
        return static_cast<int>(Call("rename", old_address, new_address));
    }
    std::uint64_t OpenDirectory(std::uint64_t path_address) {
        return static_cast<std::uint64_t>(Call("opendir", path_address));
    }
    std::uint64_t ReadDirectory(std::uint64_t directory) {
        return static_cast<std::uint64_t>(Call("readdir", directory));
    }
    int CloseDirectory(std::uint64_t directory) {
        return static_cast<int>(Call("closedir", directory));
    }
    std::int64_t ReadLinkAt(int dir_fd, std::uint64_t path_address, std::uint64_t output_address, std::uint64_t size) {
        return static_cast<std::int64_t>(Call("readlinkat", dir_fd, path_address, output_address, size));
    }

private:
    std::uint64_t info(std::uint32_t which) const {
        return armr_files_info(get(), which, nullptr);
    }
    std::uint64_t Call(const char* op, std::uint64_t a, std::uint64_t b = 0,
                       std::uint64_t c = 0, std::uint64_t d = 0) const {
        return armr_files_call(host_.get(), op, a, b, c, d);
    }
    std::unique_ptr<ArmrFiles, decltype(&armr_files_destroy)> files_;
    RustHost host_;
    bool valid_ = false;
};

}  // namespace isomr
