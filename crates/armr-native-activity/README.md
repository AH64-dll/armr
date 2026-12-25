# Single-owner guest NativeActivity (Stage A, opt-in)

The `native-jit` feature composes the actual checked AArch64 loader/ARM JIT, five Rust bionic allocation/memory calls, NativeActivity lifecycle and Rust input queue. Host GPU/media is injected through `Media` rather than hardwired: the owned CPU regression provides an 8×8 RGBA window, and the optional EGL adapter can provide real Mesa surfaces. No backend can create false success simply by reporting “handled”: the executable oracle checks guest-created output, saved state, and teardown. The caller chooses a trusted media adapter and an **isolated process**; this library is not a security boundary for arbitrary native code. Only one guest owner/thread is driven per instance; dependencies and constructors unsupported in this small route are rejected. No general APK/game, DEX, ART, official Android certification, GMS, Windows gameplay or physical input/display claims.

**Owned package:** `owned_cpu::run_staged(stage)` is the strictly scoped path for the QA synthetic unsigned, single-activity fixture staged by `armr stage-apk --authorized-local-apk`. It reads the binary Android manifest and resolves `lib/arm64-v8a/libarmrfixture.so` and `ANativeActivity_onCreate` from the allowed NativeActivity metadata. It rejects incomplete/unexpected receipts, malformed/different manifests and non-regular stage paths. It hashes the exact capped ELF bytes with the pinned, optional [RustCrypto sha2 0.10.9](https://docs.rs/crate/sha2/0.10.9) implementation (MIT OR Apache-2.0, upstream MSRV Rust 1.41, built here with Rust 1.85.1) before using the same bytes. No child process, OS-specific hashing call, or default dependency is added. Windows runtime remains unverified. Only known locally built original fixture SHA-256s may enter this path:

- CPU-window: `dd513e735a8975283bc509d5552270977ca1d925ad71d1a598179908aef7dc61`
- EGL: `a000ba13a40f79c2f698df93f2d73c610beba96267d26a2b4fa126262eb578b3`

Unsigned APKs are **not authenticated** or installed. Only these owned native artifacts and the inspected native manifest fields are verified. Use a private, freshly staged directory, not a directory concurrently writable by third parties. The allowlist is for this immutable validation sample, not an assertion about generic apps. A different compiler/flags/LOD or changed source may produce different bytes which are intentionally refused.

**Reproduce:** see `../armr-android/fixtures/activity-abi/README.md` for exact Clang 19.1.7, distribution LLD built into Rust 1.85.1, pinned Android 15.0.0_r1 NativeActivity header and original C source. QA's original unsigned APK builder lives under `fixtures/migration`. The separate `run_local_trusted_fixture` entry admits an explicitly trusted *developer-owned* ELF for toolchain bring-up; the public staged CLI never uses it without validating the reference hash.

**API:** `Driver::load(elf,export,media)`; `create(saved)`, `event(&mut activity,event)`, `pointer` and `pump`; `shutdown` cancels immediately without invoking further guest callbacks. `Media::imports` advertises only recognized services, `install` reserves its own windows/surfaces, `call` receives checked guest registers/memory at a verified import trampoline. Invalid guest code/mappings, unknown services, failed guest work and unsupported loader behaviors return errors. Input queue capabilities are revoked on removal. The portable guest JavaVM/JNIEnv tables now service the modeled JNI calls and an attached logical thread, with an owned NativeActivity instance reference; no desktop JVM/DEX/ART is implied. Optional exported JNI_OnLoad is called and its returned version validated before activity creation. Profile all releases on actual hardware before inferring speed from this regression.

Driver::load_catalog additionally admits named dependencies **only** from a caller-supplied bounded, in-memory catalog. It never resolves guest dependency names against the host filesystem. All callback entry addresses, including input callbacks, must lie inside a pinned executable allocation originating in the linked modules. An independent two-ELF test follows a real root PLT entry to the dependency's NativeActivity callback code in a different 4-GiB module slot. Select --bin catalog-activity -- ROOT.so libarmrfixture.so in the original ABI fixture crate. The same lifecycle/input/save/teardown oracle (192 guest-drawn pixels) checks this graph; missing dependency fails before entry. Static initializer/finalizer lists remain conservatively rejected by this driver.

## Optional real desktop Java oracle

The opt-in feature `desktop-probe` and explicit call `enable_owned_desktop_probe()` together activate an original fixed OpenJDK worker on the Linux host. They cannot be enabled by an APK. Rust owns the five allowed method signatures on `isomr/Probe`, validates class/instance handles, and sends typed opcodes over private pipes. The guest controls no commands, paths, class names, methods outside the allowlist, JVM options or credentials. The worker compiles only the immutable original Probe.java and checked-in ProbeWire.java embedded at host build time, in a private temporary directory, with annotation processing disabled and environment cleared. No external downloads are used. Compiler and response waits, calls, and Java heap are bounded; the worker is torn down on close/drop. The application must explicitly opt in before its activity begins. This is not general desktop class execution, an in-process JVM embedding, DEX/ART, virtualized Android system services or Google Play.

The real AArch64 guest `desktop_lifecycle.c` uses JNI method lookup, static and non-static object/void calls through actual function-table trampolines. Six operations hit the separate desktop Java instance, verifying returned singleton identity, null before mutation and identical singleton after mutation. The host rejected a nonexistent method via JNI exception, the guest cleared it, and then returned `JP` from its save callback. Both activity and backend globals are released. Disabling the worker refuses this guest, rather than simulating its returns. Guest ELF SHA256 `bd45b47cd972a5fcee2f2fc9513bb8f85f92ef8309321500797bcb870a3807c7` in the documented ABI build. Only the fixed original Linux JDK backend has been executed.

### Separate first-party staged asset canary

`owned_assets::run_staged(path)` is a second explicitly pinned fixture (not the
CPU-window or EGL image). It checks stage completion, binary manifest and entry
as above, then reads only the fixed native image and two package-owned assets
into bounded immutable buffers. It authenticates and grants those same bytes
(no broad directory grant, lookup/enumeration, path supplied by the guest, or
fallback). The guest reads every asset byte in seven-byte chunks, checks EOF,
seeks from the end, reads again, and cross-checks the direct asset buffer; its
actual callback returns the final data sample. No substituted Rust constant is
fed to the guest as file data.

Build `activity-abi/build.py --staged-asset-probe` with the header/compiler
recipe in the fixture README. ELF SHA-256:
`85cdef414e7ff5112c7998471f298d20682c7045566a3dd6192e30fa3bfaa450`
(Clang 19.1.7 and the Rust 1.85.1 linker; a different ELF is intentionally
refused). Use QA's `fixtures/migration/native-activity/build_unsigned_fixture.py
--trusted-owned-elf guest.so --out owned.apk`, then `armr stage-apk
--authorized-local-apk owned.apk <new-private-dir>`. Run the ABI fixture crate
with `--bin staged-assets -- <new-private-dir>`. Two files, 77 bytes;
guest save `ff b1 4d`, no remaining heap allocations after teardown. The two
path/length/SHA pins are in `owned_stage.rs`. Extra files are not admitted or
authenticated. The fixture is unsigned, never installed, never distributed with
third-party game data and this verifier is not APK signature verification.
Verify negative cases with the adjacent `verify_staged_assets.py --runner
<compiled-staged-assets> --owned-stage <new-private-dir>`. Linux was executed;
Windows reparse-point defenses were compile-checked, not tested on Windows.

JNI primitive element smoke: `activity-abi/build.py --array-probe`, then fixture
`--bin array-lifecycle -- array.so`. The actual guest checks byte/int/long
array descriptors, region writes/reads, non-null zero-length copies, Java
aliases, one-byte isCopy, verified guest alignment and independent writable
buffers. COMMIT updates the Java array while retaining the copy; ABORT discards
later edits even while a Java exception is pending; mode 0 copies back and
retires the mapping. This exercises JNI slots 184,187,188,192,195,196 beyond the
existing region operations. Copy semantics follow the [JNI functions
specification](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/functions.html#releaseprimitivetypearrayelements-routines).
No general primitive-class hierarchy, zero-copy critical sections or cross-thread
guest VM execution is implied.
