// Host-side check of the guest file system (BionicFileSystem) on the real
// host file system. No game payload and no JIT: it calls the members the
// guest's open/read/write/stat/... imports land on and checks the results
// and errno values a bionic guest would see. Runs on Windows and Linux.

#include "bionic_files.h"
#include "bionic_thread_state.h"
#include "guest_address_space.h"
#include "guest_heap.h"

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <random>
#include <string>
#include <system_error>
#include <vector>

namespace fs = std::filesystem;

namespace {

constexpr std::uint64_t kReadOnly = 0;
constexpr std::uint64_t kWriteOnly = 1;
constexpr std::uint64_t kReadWrite = 2;
constexpr std::uint64_t kCreate = 0x40;
constexpr std::uint64_t kExclusive = 0x80;
constexpr std::uint64_t kTruncate = 0x200;
constexpr int kGetLock = 5;
constexpr int kSetLock = 6;
constexpr int kNoEntry = 2;
constexpr int kTryAgain = 11;
constexpr int kAccessDenied = 13;
constexpr int kExists = 17;
constexpr int kIsDirectory = 21;

int g_failures = 0;

void Check(bool condition, const char* what) {
    std::printf("%s %s\n", condition ? "PASS" : "FAIL", what);
    if (!condition) ++g_failures;
}

class Guest {
public:
    Guest()
        : heap_(0x710000000000ULL, 16U * 1024U * 1024U), memory_(&heap_),
          threads_(&heap_) {
        attached_ = threads_.AttachCurrentThread(&error_);
    }
    ~Guest() {
        if (attached_) (void)threads_.DetachCurrentThread(&error_);
    }

    bool attached() const { return attached_; }
    isomr::GuestHeap* heap() { return &heap_; }
    isomr::GuestAddressSpace* memory() { return &memory_; }
    isomr::BionicThreadState* threads() { return &threads_; }

    std::uint64_t String(const std::string& text) {
        const std::uint64_t address = heap_.Callocate(1, text.size() + 1);
        if (address != 0) (void)memory_.Write(address, text.c_str(), text.size() + 1);
        return address;
    }
    std::uint64_t Buffer(std::size_t size) { return heap_.Callocate(1, size); }
    std::string Read(std::uint64_t address, std::size_t size) {
        std::string text(size, '\0');
        if (!memory_.Read(address, text.data(), size)) return "<unreadable>";
        return text;
    }
    int Errno() {
        std::int32_t value = -1;
        std::string ignored;
        if (!threads_.ReadCurrentErrno(&value, &ignored)) return -1;
        return value;
    }
    void ClearErrno() {
        std::string ignored;
        (void)threads_.SetCurrentErrno(0, &ignored);
    }

private:
    isomr::GuestHeap heap_;
    isomr::GuestAddressSpace memory_;
    isomr::BionicThreadState threads_;
    std::string error_;
    bool attached_ = false;
};

void WriteHostFile(const fs::path& path, const std::string& text) {
    std::ofstream out(path, std::ios::binary);
    out << text;
}

}  // namespace

int main() {
    std::error_code error;
    const fs::path root =
        fs::temp_directory_path(error) / ("armr-files-smoke-" +
                                          std::to_string(std::random_device{}()));
    fs::remove_all(root, error);
    fs::create_directories(root / "app" / "assets");
    fs::create_directories(root / "data");
    fs::create_directories(root / "outside");
    WriteHostFile(root / "app" / "assets" / "hello.txt", "hello");
    WriteHostFile(root / "outside" / "secret.txt", "secret");
    fs::create_directory_symlink(root / "outside", root / "app" / "escape",
                                 error);
    const bool have_escape_link = !error;

    Guest guest;
    Check(guest.attached(), "guest thread state attached");
    isomr::BionicFileSystem files(
        guest.heap(), guest.memory(), guest.threads(),
        {{"/app", (root / "app").wstring(), false},
         {"/data", (root / "data").wstring(), true}},
        "/data");
    Check(files.mount_count() == 2 && files.configuration_valid(),
          "both mounts resolve and /data is the working directory");

    // Reading a read-only asset, with seeks and a positional read.
    const int hello =
        files.Open(guest.String("/app/assets/hello.txt"), kReadOnly, 0);
    Check(hello >= 3, "open a read-only asset");
    const std::uint64_t buffer = guest.Buffer(64);
    Check(files.Read(hello, buffer, 5) == 5 &&
              guest.Read(buffer, 5) == "hello",
          "read the asset's bytes");
    Check(files.Lseek64(hello, 1, 0) == 1, "lseek to offset 1");
    Check(files.Pread64(hello, buffer, 2, 0) == 2 &&
              guest.Read(buffer, 2) == "he" &&
              files.Lseek64(hello, 0, 1) == 1,
          "pread leaves the file offset where it was");
    const std::uint64_t stat_buffer = guest.Buffer(sizeof(isomr::BionicStat64));
    isomr::BionicStat64 stat{};
    Check(files.Fstat(hello, stat_buffer) == 0 &&
              guest.memory()->Read(stat_buffer, &stat, sizeof(stat)) &&
              stat.size == 5 && (stat.mode & 0170000U) == 0100000U,
          "fstat reports a 5-byte regular file");
    Check(files.Close(hello) == 0, "close the asset");

    // The read-only mount refuses writes.
    guest.ClearErrno();
    Check(files.Open(guest.String("/app/new.txt"), kCreate | kWriteOnly,
                     0644) == -1 &&
              guest.Errno() == kAccessDenied,
          "creating a file on the read-only mount fails with EACCES");

    // Writing on the writable mount, relative to the working directory.
    const int data = files.Open(guest.String("a.txt"),
                                kCreate | kReadWrite | kTruncate, 0644);
    Check(data >= 3, "create a.txt relative to the working directory");
    const std::uint64_t text = guest.String("abcdef");
    const std::uint64_t patch = guest.String("XY");
    Check(files.Write(data, text, 6) == 6, "write six bytes");
    Check(files.Pwrite64(data, patch, 2, 2) == 2, "pwrite two bytes at 2");
    Check(files.Lseek64(data, 0, 0) == 0 && files.Read(data, buffer, 6) == 6 &&
              guest.Read(buffer, 6) == "abXYef",
          "the file now reads abXYef");
    Check(files.Truncate(data, 4) == 0 && files.Sync(data) == 0,
          "ftruncate to 4 bytes and fsync");
    Check(files.Close(data) == 0, "close a.txt");
    Check(files.Stat(guest.String("/data/a.txt"), stat_buffer) == 0 &&
              guest.memory()->Read(stat_buffer, &stat, sizeof(stat)) &&
              stat.size == 4,
          "stat by path sees the truncated size");
    guest.ClearErrno();
    Check(files.Open(guest.String("/data/a.txt"),
                     kCreate | kExclusive | kWriteOnly, 0644) == -1 &&
              guest.Errno() == kExists,
          "O_EXCL on an existing file fails with EEXIST");

    // Directories.
    Check(files.MakeDirectory(guest.String("/data/dir"), 0755) == 0,
          "mkdir /data/dir");
    guest.ClearErrno();
    Check(files.MakeDirectory(guest.String("/data/dir"), 0755) == -1 &&
              guest.Errno() == kExists,
          "a second mkdir fails with EEXIST");
    const std::uint64_t listing = files.OpenDirectory(guest.String("/data"));
    std::vector<std::string> names;
    if (listing != 0) {
        for (;;) {
            const std::uint64_t entry = files.ReadDirectory(listing);
            if (entry == 0) break;
            isomr::BionicDirent64 dirent{};
            (void)guest.memory()->Read(entry, &dirent, sizeof(dirent));
            names.emplace_back(dirent.name);
        }
        (void)files.CloseDirectory(listing);
    }
    Check(names == std::vector<std::string>{".", "..", "a.txt", "dir"},
          "readdir lists ., .., a.txt, dir in order");

    // Rename, unlink and rmdir.
    Check(files.Rename(guest.String("/data/a.txt"),
                       guest.String("/data/dir/b.txt")) == 0,
          "rename a.txt into dir/b.txt");
    guest.ClearErrno();
    Check(files.Stat(guest.String("/data/a.txt"), stat_buffer) == -1 &&
              guest.Errno() == kNoEntry,
          "the old name is gone (ENOENT)");
    guest.ClearErrno();
    Check(files.Unlink(guest.String("/data/dir")) == -1 &&
              guest.Errno() == kIsDirectory,
          "unlink on a directory fails with EISDIR");
    Check(files.Unlink(guest.String("/data/dir/b.txt")) == 0 &&
              files.Remove(guest.String("/data/dir")) == 0,
          "unlink the file, then remove the empty directory");

    // Containment: nothing outside the mounts is reachable.
    guest.ClearErrno();
    Check(files.Open(guest.String("/app/../outside/secret.txt"), kReadOnly,
                     0) == -1 &&
              guest.Errno() == kAccessDenied,
          "a .. component is refused (EACCES)");
    if (have_escape_link) {
        guest.ClearErrno();
        Check(files.Open(guest.String("/app/escape/secret.txt"), kReadOnly,
                         0) == -1 &&
                  guest.Errno() == kAccessDenied,
              "a link that leads out of the mount is refused (EACCES)");
    } else {
        std::printf("SKIP the escaping-link check: this host refused to make "
                    "a directory link\n");
    }

    // Byte-range locks between two open files.
    const int first = files.Open(guest.String("/data/lock.txt"),
                                 kCreate | kReadWrite, 0644);
    const int second = files.Open(guest.String("/data/lock.txt"), kReadWrite, 0);
    Check(first >= 3 && second >= 3, "open lock.txt twice");
    const std::uint64_t lock_buffer = guest.Buffer(sizeof(isomr::BionicFlock));
    isomr::BionicFlock lock{};
    lock.type = 1;  // F_WRLCK, whole file
    (void)guest.memory()->Write(lock_buffer, &lock, sizeof(lock));
    Check(files.FileControl(first, kSetLock, lock_buffer) == 0,
          "the first file takes a whole-file write lock");
    (void)guest.memory()->Write(lock_buffer, &lock, sizeof(lock));
    guest.ClearErrno();
    Check(files.FileControl(second, kSetLock, lock_buffer) == -1 &&
              guest.Errno() == kTryAgain,
          "the second file is refused with EAGAIN");
    (void)guest.memory()->Write(lock_buffer, &lock, sizeof(lock));
    isomr::BionicFlock answer{};
    Check(files.FileControl(second, kGetLock, lock_buffer) == 0 &&
              guest.memory()->Read(lock_buffer, &answer, sizeof(answer)) &&
              answer.type == 1,
          "F_GETLK from the second file reports the write lock");
    isomr::BionicFileSystem::ProcessExitLockCleanup cleanup{};
    std::string cleanup_error;
    Check(files.ReleaseLocksForProcessExit({}, &cleanup, &cleanup_error) &&
              cleanup.records == 1,
          "process exit releases the held lock");
    (void)guest.memory()->Write(lock_buffer, &lock, sizeof(lock));
    Check(files.FileControl(second, kSetLock, lock_buffer) == 0,
          "after the release the second file gets the lock");
    (void)files.Close(first);
    (void)files.Close(second);

    // Pseudo files, pipes and free space.
    const int random = files.Open(guest.String("/dev/urandom"), kReadOnly, 0);
    Check(random >= 3 && files.Read(random, buffer, 16) == 16,
          "read 16 bytes from /dev/urandom");
    (void)files.Close(random);
    const int cpuinfo = files.Open(guest.String("/proc/cpuinfo"), kReadOnly, 0);
    Check(cpuinfo >= 3 && files.Read(cpuinfo, buffer, 9) == 9 &&
              guest.Read(buffer, 9) == "processor",
          "/proc/cpuinfo is served from memory");
    (void)files.Close(cpuinfo);
    const std::uint64_t pipe_ends = guest.Buffer(8);
    std::int32_t ends[2]{};
    Check(files.Pipe(pipe_ends) == 0 &&
              guest.memory()->Read(pipe_ends, ends, sizeof(ends)) &&
              files.Write(ends[1], guest.String("ping"), 4) == 4 &&
              files.Read(ends[0], buffer, 4) == 4 &&
              guest.Read(buffer, 4) == "ping",
          "a pipe carries bytes from its write end to its read end");
    (void)files.Close(ends[0]);
    (void)files.Close(ends[1]);
    const std::uint64_t vfs_buffer = guest.Buffer(sizeof(isomr::BionicStatVfs));
    isomr::BionicStatVfs vfs{};
    Check(files.StatVfs(guest.String("/data"), vfs_buffer) == 0 &&
              guest.memory()->Read(vfs_buffer, &vfs, sizeof(vfs)) &&
              vfs.block_size > 0 && vfs.block_count > 0 &&
              (vfs.flags & 1U) == 0,
          "statvfs on /data reports a writable volume with free space");
    Check(files.open_file_count() == 0 && files.open_directory_count() == 0,
          "no descriptor or directory is left open");

    fs::remove_all(root, error);
    std::printf("%s: %d failure(s)\n", g_failures == 0 ? "OK" : "FAILED",
                g_failures);
    return g_failures == 0 ? 0 : 1;
}
