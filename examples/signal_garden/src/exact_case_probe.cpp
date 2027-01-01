#include <android/asset_manager.h>
#include <android/log.h>
#include <android/native_activity.h>
#include <errno.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

extern "C" void armr_signal_garden_original_onCreate(ANativeActivity*, void*, size_t);

namespace {
constexpr size_t kStored = 257, kPacked = 4096, kNested = 37;
const char kPackA[] = "ARMR-exact-case-packed-A|0123456789|";
const char kPackB[] = "armr-EXACT-CASE-PACKED-B|abcdefghij|";

[[noreturn]] void fail(const char* where) {
    __android_log_print(ANDROID_LOG_ERROR, "armr",
                        "ARMR_EXACT_CASE result=fail check=%s", where);
    _exit(86);
}

void need(bool ok, const char* where) { if (!ok) fail(where); }

void fill(unsigned kind, uint8_t* p, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        if (kind == 0) p[i] = uint8_t((i * 37u + 11u) & 0xffu);
        else if (kind == 1) p[i] = uint8_t(((i * 53u + 7u) & 0xffu) ^ 0xa5u);
        else if (kind == 2) p[i] = uint8_t(kPackA[i % (sizeof(kPackA) - 1)]);
        else if (kind == 3) p[i] = uint8_t(kPackB[i % (sizeof(kPackB) - 1)]);
        else p[i] = uint8_t((i * 29u + 3u) & 0xffu);
    }
}

AAsset* open_asset(AAssetManager* mgr, const char* name, size_t len) {
    AAsset* a = AAssetManager_open(mgr, name, AASSET_MODE_UNKNOWN);
    need(a != nullptr, name);
    need(AAsset_getLength(a) == off_t(len), "asset-length");
    return a;
}

void read_exact(AAsset* a, uint8_t* dst, size_t n, const char* where) {
    size_t off = 0;
    while (off < n) {
        int r = AAsset_read(a, dst + off, n - off);
        need(r > 0 && size_t(r) <= n - off, where);
        off += size_t(r);
    }
}

void check_api(AAssetManager* mgr, const char* name, unsigned kind, size_t len) {
    uint8_t want[kPacked], got[kPacked], part[61];
    fill(kind, want, len);

    AAsset* a = open_asset(mgr, name, len);
    size_t off = 0;
    while (off < len) {
        size_t take = len - off < sizeof(part) ? len - off : sizeof(part);
        int r = AAsset_read(a, part, take);
        need(r > 0 && size_t(r) <= take, "asset-read");
        need(memcmp(part, want + off, size_t(r)) == 0, "asset-read-bytes");
        off += size_t(r);
    }
    uint8_t extra = 0;
    need(AAsset_read(a, &extra, 1) == 0, "asset-read-eof");
    AAsset_close(a);

    a = open_asset(mgr, name, len);
    const void* buffer = AAsset_getBuffer(a);
    need(buffer != nullptr, "asset-buffer");
    need(memcmp(buffer, want, len) == 0, "asset-buffer-bytes");
    AAsset_close(a);

    a = open_asset(mgr, name, len);
    need(AAsset_seek(a, 31, SEEK_SET) == off_t(31), "asset-seek-set");
    read_exact(a, got, len - 31, "asset-seek-read");
    need(memcmp(got, want + 31, len - 31) == 0, "asset-seek-bytes");
    need(AAsset_seek(a, -17, SEEK_END) == off_t(len - 17), "asset-seek-end");
    read_exact(a, got, 17, "asset-end-read");
    need(memcmp(got, want + len - 17, 17) == 0, "asset-end-bytes");
    AAsset_close(a);
}

void check_stored_fds(AAssetManager* mgr) {
    AAsset* a = open_asset(mgr, "ProbeStored.bin", kStored);
    AAsset* b = open_asset(mgr, "probestored.bin", kStored);
    off_t sa = -1, la = -1, sb = -1, lb = -1;
    int fa = AAsset_openFileDescriptor(a, &sa, &la);
    int fb = AAsset_openFileDescriptor(b, &sb, &lb);
    need(fa >= 0 && fb >= 0 && fa != fb, "stored-fd-open");
    need(sa == 0 && sb == 0 && la == off_t(kStored) && lb == off_t(kStored), "stored-fd-range");
    AAsset_close(a); AAsset_close(b); // exported descriptors outlive the Asset objects

    uint8_t want_a[kStored], want_b[kStored], got_a[kStored], got_b[kStored];
    fill(0, want_a, kStored); fill(1, want_b, kStored);
    size_t off = 0;
    while (off < kStored) {
        ssize_t r = pread(fa, got_a + off, kStored - off, sa + off_t(off));
        if (r < 0 && errno == EINTR) continue;
        need(r > 0 && size_t(r) <= kStored - off, "stored-fd-read-a");
        off += size_t(r);
    }
    off = 0;
    while (off < kStored) {
        ssize_t r = pread(fb, got_b + off, kStored - off, sb + off_t(off));
        if (r < 0 && errno == EINTR) continue;
        need(r > 0 && size_t(r) <= kStored - off, "stored-fd-read-b");
        off += size_t(r);
    }
    need(memcmp(got_a, want_a, kStored) == 0, "stored-fd-bytes-a");
    need(memcmp(got_b, want_b, kStored) == 0, "stored-fd-bytes-b");
    need(memcmp(got_a, got_b, kStored) != 0, "stored-fd-different");
    need(lseek(fa, 0, SEEK_CUR) == 0 && lseek(fb, 0, SEEK_CUR) == 0, "stored-fd-independent-cursor");
    need(write(fa, want_a, 1) == -1, "stored-fd-readonly");
    need(close(fa) == 0 && close(fb) == 0, "stored-fd-close");
}

void check_compressed_fd_refused(AAssetManager* mgr) {
    const char* names[] = {"ProbePacked.bin", "probepacked.bin"};
    for (const char* name : names) {
        AAsset* a = open_asset(mgr, name, kPacked);
        off_t start = -1, len = -1;
        int fd = AAsset_openFileDescriptor(a, &start, &len);
        need(fd < 0 && start == -1 && len == -1, "compressed-fd-not-refused");
        AAsset_close(a);
    }
}

void check_list(AAssetManager* mgr) {
    AAssetDir* d = AAssetManager_openDir(mgr, "");
    need(d != nullptr, "list-root-open");
    int a = 0, b = 0, c = 0, e = 0, palette = 0, root_total = 0;
    while (const char* n = AAssetDir_getNextFileName(d)) {
        ++root_total;
        if (strcmp(n, "ProbeStored.bin") == 0) ++a;
        else if (strcmp(n, "probestored.bin") == 0) ++b;
        else if (strcmp(n, "ProbePacked.bin") == 0) ++c;
        else if (strcmp(n, "probepacked.bin") == 0) ++e;
        else if (strcmp(n, "palette.bin") == 0) ++palette;
    }
    AAssetDir_close(d);
    need(root_total == 5 && a == 1 && b == 1 && c == 1 && e == 1 && palette == 1, "list-root-exact");

    d = AAssetManager_openDir(mgr, "Nested");
    need(d != nullptr, "list-nested-open");
    int total = 0, nested = 0;
    while (const char* n = AAssetDir_getNextFileName(d)) {
        ++total;
        if (strcmp(n, "ProbeNested.bin") == 0) ++nested;
    }
    AAssetDir_close(d);
    need(total == 1 && nested == 1, "list-nested-exact");

    d = AAssetManager_openDir(mgr, "nested");
    if (d != nullptr) {
        int bad = 0;
        while (AAssetDir_getNextFileName(d) != nullptr) ++bad;
        AAssetDir_close(d);
        need(bad == 0, "list-wrong-case-dir");
    }
}

void check_wrong_case(AAssetManager* mgr) {
    const char* misses[] = {
        "PROBESTORED.BIN", "ProbeStored.BIN", "probestored.BIN",
        "PROBEPACKED.BIN", "ProbePacked.BIN", "probepacked.BIN",
        "nested/ProbeNested.bin", "Nested/probenested.bin"
    };
    for (const char* name : misses) {
        AAsset* a = AAssetManager_open(mgr, name, AASSET_MODE_UNKNOWN);
        if (a != nullptr) {
            AAsset_close(a);
            fail(name);
        }
    }
}

void run_probe(AAssetManager* mgr) {
    need(mgr != nullptr, "asset-manager");
    const struct { const char* name; unsigned kind; size_t len; } files[] = {
        {"ProbeStored.bin", 0, kStored},
        {"probestored.bin", 1, kStored},
        {"ProbePacked.bin", 2, kPacked},
        {"probepacked.bin", 3, kPacked},
        {"Nested/ProbeNested.bin", 4, kNested},
    };
    for (const auto& f : files) check_api(mgr, f.name, f.kind, f.len);
    check_stored_fds(mgr);
    check_compressed_fd_refused(mgr);
    check_list(mgr);
    check_wrong_case(mgr);

    __android_log_print(ANDROID_LOG_INFO, "armr",
        "ARMR_EXACT_CASE result=ok stored_fd=2 compressed_fd_refused=2 listed=5 wrong_case_misses=8");
}
} // namespace

extern "C" void ANativeActivity_onCreate(ANativeActivity* activity, void* savedState, size_t savedStateSize) {
    need(activity != nullptr && activity->assetManager != nullptr, "activity");
    run_probe(activity->assetManager);
    armr_signal_garden_original_onCreate(activity, savedState, savedStateSize);
}
