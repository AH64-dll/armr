# Real AArch64 NativeActivity CPU fixture

This opt-in fixture uses unchanged first-party `fixtures/migration/native-activity/activity.c` and `pattern.h` with the real Android 15.0.0_r1 [ANativeActivity header](https://android.googlesource.com/platform/frameworks/native/+/refs/tags/android-15.0.0_r1/include/android/native_activity.h). The build checks the header hash, both struct sizes and all callback offsets, and supplies declarations for the small NDK/libc subset used by the C. It does **not** require the Android SDK, NDK, an external APK, a desktop JVM, third-party game files, Google services or credentials. This is not a signed APK build, Android certification or ART verification.

On x86-64 Linux with Python 3, Clang, LLD, Rust, the pinned native Dynarmic build and the decoded original AOSP header available:

```sh
here=crates/armr-android/fixtures/activity-abi
python3 "$here/build.py" --source-dir fixtures/migration/native-activity \
  --native-header /path/to/native_activity.h --clang /path/to/clang --lld /path/to/ld.lld \
  --out /tmp/libarmrfixture.so
RUSTFLAGS="-L native=$ARMR_NATIVE_LIB_DIR" LD_LIBRARY_PATH="$ARMR_NATIVE_LIB_DIR" \
  cargo run --offline --locked --release --manifest-path "$here/Cargo.toml" -- /tmp/libarmrfixture.so
```

AArch64 code actually registers the 10 callbacks in guest memory, locks a synthetic CPU window buffer, draws and posts it. The Rust input queue dispatches down/up to the guest-provided looper callback; the guest changes phase, allocates its saved state and later restores it in a fresh instance. Three captured 8×8 RGBA frames are compared **in full**, including asymmetric corners and unchanged row padding. Paused redraw does not present, both destruction callbacks zero the instance, allocations are balanced; an action after destruction is refused. The Linux host uses a headless memory compositor and bounded fixture malloc/copy services. No physical touch, Android OS display or live application compatibility is implied. The original CPU renderer does not use the Java fields, but a separate synthetic JNI-lifecycle fixture exercises the installed guest tables and activity instance reference (no desktop JVM).

Reference run (Linux, Clang 19.1.7, rust toolchain 1.85.1 LLD 19, core d416c33 and input 3ceecbf). Original C SHA256 `697cd8f2d387c19f3b5f1dd830314b983f8e57c3262b87c0cce146eb3960b805`, ELF SHA256 `dd513e735a8975283bc509d5552270977ca1d925ad71d1a598179908aef7dc61`. Only first-party source is committed; no toolchains or binaries are vendored.

```
ARMR_NATIVE_ACTIVITY_CPU PASS create=2 posts=3 pixels=192 padding_rows=24 touch_handled=2 save=AQ1!:01 restore=ok destroy=2 allocations=0
```

The shared runner now uses `armr-bionic`'s checked allocator/memcpy/memcmp and owner TLS, and the actual `armr-input` guest event queue. To exercise staging, pass `--staged /path/to/fresh-owned-fixture-stage` in place of the ELF. The CPU and EGL variants can also be built from the same original C with the optional `--egl-headers /path/to/Khronos/includes` flag selecting EGL. An SDK/NDK remains unnecessary for this **ABI-only** test; no full Android compatibility is implied.

To exercise the real guest JNI overlap, run the same build.py command with --jni-probe and a fresh output filename. The jni-lifecycle binary taking /path/to/good.so checks the exported JNI_OnLoad/JavaVM::GetEnv/JNIEnv::GetVersion plus the activity's own JNI class identity, its instance reference, string length including a modified NUL, a guest-generated save, and lifetime of implicit local references. Compile with --jni-probe --negative-jni-version, then pass the negative .so plus --expect-unsupported-onload to check explicit refusal before activity creation. This is not ART or a live desktop JVM.

For the separate real desktop Java process, compile the first-party ABI fixture using build.py --desktop-probe. Then run the fixture crate with --features desktop-probe --bin desktop-lifecycle -- /path/to/desktop.so . The reference Linux machine uses Java 21 and its compiler module at /usr/bin/java. There is no dependency on a game, Android SDK, third-party Java classes, GMS or a provider key.
