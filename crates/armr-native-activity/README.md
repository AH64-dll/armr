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

The fixture catalog may now contain at most 128 combined ELF initializer and
finalizer entries. The loader validates their source segments, runs dependency
constructors before the root's `JNI_OnLoad`, with a single guest-owned argv and
empty environment (no host credentials/paths). It revalidates executable origin
on entry. `finish_process()` is an explicit normal close only when no Activity
is alive: optional root `JNI_OnUnload` first, then validated destructors in
reverse. It is terminal even if a callback faults. No guest destructor runs in
Drop or after a cancelled/failed session; dropping the host process state
reclaims outstanding host-owned resources, not by running guest cleanup.

Use `build.py --process-probe --out root.so` with the same compiler arguments,
and optionally `--process-helper-out libarmrprocess.so` for the 2-DSO variant.
Run the fixture `--bin process-lifecycle -- root.so [libarmrprocess.so]`. The
two-module fixture's dependency constructor allocates first, the root checks
and advances its marker, and the validated save depends on JNI_OnLoad seeing
the correct result. Teardown is confirmed by two allocations freed only in the
correct cross-DSO order. A cancelled process refuses normal close and does not
run finalizers. Based on the constructor/destructor call and ordering conventions
in [AOSP Bionic linker](https://android.googlesource.com/platform/bionic/+/refs/heads/main/linker/linker_soinfo.cpp).
This is not arbitrary Android startup, DEX loading, or cross-thread Java.

For the tagged TLS version add `--process-tls --process-helper-out libarmrprocess.so`
while compiling `--process-probe`. Requires the parser's bounded initial-exec TLS
support (A2 2184981). This version targets the API 29 native ELF TLS ABI; the
fixture's simulated NativeActivity SDK value is not proof of a full Android API level.
The main guest thread maps the relocated ELF template after bionic's 64-byte
prefix. Both root and helper have real `PT_TLS`, with initialized data and zero
initialization. Constructors, JNI_OnLoad, Activity/save, JNI_OnUnload and
destructors read/write local and imported TLS through TPIDR_EL0. Run the same
process-lifecycle oracle with the two images. This does not implement arbitrary
late-loaded TLS or Java worker attachment. The staged package allowlist did not
change.

`--shutdown-probe` / `--bin shutdown-lifecycle` intentionally leaves a guest
string copy, a mutated but uncommitted array copy, and a global array reference
alive. Both explicit normal process close and cancellation dispose of these
host-owned leases without calling guest code to do so. Ordinary Activity
destruction alone does not invalidate process-wide Java objects. Shutdown
rejects all later native events and normal-close attempts.

### End-to-end staged two-library TLS and asset package

`owned_graph::run_staged(dir)` admits *only* the fixed first-party fixture graph.
Five staged payloads are pinned **before constructors**: the exact original
UTF-8 or UTF-16 binary-XML manifest, `libarmrfixture.so` (SHA
`5c5b2ac2e947df7b4a59231f4445a9de268e030d13cb8d52ecdb4efad77c8316`),
its actual DT_NEEDED `libarmrprocess.so` (SHA
`d2d24670944af758d6b895bf92b2c60aeba9ac0ef2708125420b912e4e17385c`),
and two named immutable assets. A five-file complete CRC receipt without an
incomplete marker is also required. These direct allowlists are for fixture
reproducibility; they are not an app signature check or an OS sandbox.

Build with the preceding `--process-probe --process-tls --process-helper-out
libarmrprocess.so --out libarmrfixture.so` instructions and add
`--process-package`. QA's `build_unsigned_fixture.py --trusted-owned-elf
libarmrfixture.so --trusted-owned-helper libarmrprocess.so --out pack.apk` fixes
the entry names, then `armr stage-apk --authorized-local-apk pack.apk DIR`.
Run the fixture crate's `--bin staged-graph -- DIR`, or call that same Rust
API. Two isolated guest instances check normal vs cancelled teardown. All
77 asset bytes are read by *guest code in that package*; the JNI/process
ordering and live TLS markers must be correct for the guest to produce
`04 ff b1 4d`. The normal route calls three initializers, JNI_OnLoad, Activity,
JNI_OnUnload and three reverse finalizers, leaving zero guest allocations; the
cancelled route never executes guest cleanup. Run first-party
`verify_staged_assets.py --graph --runner <staged-graph-binary> --owned-stage DIR`
for modified/missing/linked/oversized files, swapped DSOs, wrong receipt or
manifest, and incomplete stage negative controls. Unknown additional stage
files are never loaded, mounted or considered part of the admitted graph.

`--callbacks-probe` / `--bin callbacks-lifecycle`: compiled against the pinned
AOSP 16-slot ANativeActivityCallbacks layout. The guest installs all callbacks,
checks stable window/queue identity and content rect coordinates, serializes
its observed mask and frees its last allocation only after all 16 genuinely
ran. The host passes a read-only temporary guest ARect; invalid ordering is
refused before dispatch and its address is not retained after the callback.
Headless callback ABI evidence only, not device-window or soft-keyboard parity.

`ANativeActivity_finish`: on the serial guest Activity thread, posting finish
returns immediately. A host calls `drain_finish_request(&mut activity)` at an
event-loop safe point. `false` means no request; `true` means that Activity has
already been destroyed after the required pause, input/window retirement and
stop. Callbacks are not invoked reentrantly by the guest import. Repeated
requests coalesce; a pending finish blocks new input and non-teardown work.
The next Activity uses a fresh non-recycled address; an old pointer cannot finish
its replacement. The `--finish-probe` / `finish-lifecycle` fixture verifies
normal ordering and stale rejection. This is not an implementation of guest
worker-thread finish or all Android framework UI. External destruction or
cancellation is not a finish request: do not poll drain on a retired Activity.

### An owned NativeActivity that loads another library while running

The `load_owned_namespace` diagnostic joins the same Rust guest module registry
used for startup with six actual guest libdl calls (`dlopen`, `dlsym`,
`dlclose`, `dlerror`, `dladdr`, and `dl_iterate_phdr`). The separately
named mode keeps the simple fixed-graph loader and existing staged APK
allowlists unchanged. Catalog names select **only exact bytes passed by the
embedding caller**, never host files or host library entrypoints. Mapped
guest code origins are refreshed when opening/initializing modules, including
the owning thread’s pending transaction. A nested constructor or PHDR callback
uses a separate guarded stack, preserves the paused CPU context, and shares
the outer execution budget. Up to eight nested calls and 128 initializer hooks;
known modules only during teardown. Normal close runs JNI_OnUnload and reverse
guest destructors; cancellation runs no guest code.

For the *specific* hash-checked original workload, compile the four DSOs from
`native/dynarmic-ffi/fixtures/activity_loader/build.py` with the pinned ABI
headers/recipe there. With the usual native bridge installed, run:

    cargo run --release --manifest-path crates/armr-android/fixtures/activity-abi/Cargo.toml --bin namespace-lifecycle -- /path/to/four-built-dsos

The startup provider owns static TLS; the root constructor looks up its own
code and the provider’s TLS through the pending namespace. Actual JNI_OnLoad
gets its env/version. Activity creation opens an initially unloaded TLS-free
library; that library’s constructor reenters its own handle, resolves a
symbol and its containing module, and receives three guest PHDR callbacks.
It installs its own save callback into the root’s Activity. The callback uses
real JNI class identity and returns six bytes, including a cross-process
restore counter. The guest checks two distinct negative opens: a present DSO
with an unsupported new TLS template and an absent name. The harness also
withholds the startup provider or the late library separately. Three reverse
finalizers free all three allocations only after the expected lifecycle.
One more process verifies cancellation never calls these finalizers.

This is a headless single-owner Linux JIT proof using first-party C sources,
not a game, APK launch, ART, dynamic TLS-growth, arbitrary native-code sandbox
or Windows device test. Guarded stacks preserve caller-local values but do not
claim same-stack backtracing/unwinding across loader callbacks. Libraries stay
mapped until process exit; closing the last guest handle is not an unload.
Build hashes depend on exact clang/lld/headers; unknown bytes are refused and
must not be accepted just to make the test pass.

### C9: guest-created pthreads and the JavaVM

Enable `worker-jni` for this **separate** source-owned x86-64 Linux JIT
diagnostic. Compile `worker_jni.c` with `activity-abi/build.py --worker-jni`
and the same pinned AOSP header and tools. Use the multicore native bridge
with the shared-monitor ABI, not the older serial-only library, then run:

    cargo run --release --manifest-path crates/armr-android/fixtures/activity-abi/Cargo.toml --features worker-jni --bin worker-jni -- /path/to/verified/guest.so

The AArch64 JNI_OnLoad actually calls pthread_create and pthread_join twice.
One worker gets JNI_EDETACHED before its first attach, rejects an unsupported
version, attaches idempotently, reads a genuine shared global string, raises
a private exception, detaches, and reattaches with a fresh env and no pending
exception. The other worker deliberately omits detach; cleanup is explicitly
recorded, before Bionic reclaims its TLS/stack. The primary checks its own
exception state was not changed and releases the global. No owner, reference
or VM table survives normal close. Every env is tied to the logical TID,
its confirmed guest TLS allocation and a nonrecycled read-only object-table
mapping; shared SVC stubs are read/execute only. No JVM work holds the
machine lock across any guest instruction, join or callback.

This doesn't yet merge this optional scheduler with the normal serial media
or NativeActivity Driver. No host JVM or ART is used. A restricted JNI object/
exception/string subset is backed, not all serial JNI operations. Optional
attach arguments permit supported versions and null name/group only. Daemon
attach, Java thread naming/groups, arbitrary Java frames, desktop JNI on
worker threads and arbitrary app execution remain unverified/unsupported.

### C10: the same NativeActivity and JavaVM on a real guest worker

The opt-in `SharedActivity` headless backend runs the main native callbacks
and the guest-created pthread(s) on one JIT machine, sharing the same bionic
heap, VM, static TLS layout and admitted executable mapping receipts. The
Activity's borrowed global Java object remains alive until every worker has
retired. Implicit local frames wrap the primary's callbacks. Normal close
runs JNI_OnUnload only after Activity destruction and worker completion.
Destruction with a live worker is refused; cancellation interrupts and joins
workers before releasing Activity and VM roots, without executing any new
guest cleanup callbacks. Failed worker drain prevents that release.

Build the original AArch64 `worker_activity.c` with the common pinned header
and toolchain and `activity-abi/build.py --worker-activity`, then run:

    cargo run --release --manifest-path crates/armr-android/fixtures/activity-abi/Cargo.toml --features worker-jni --bin shared-activity -- /path/to/verified/guest.so

Reference source SHA-256 `3508e922651452d0e4f05f3f78d3d22ff886ca6fa1ee5e2f9dfdc8a044854ec4`;
ELF `3bcdecce151885ac1b4295a0062fc7d1cc439233c7f9baa9b4a74010dff4c851`.
The guest checks its VM and per-thread environment, class of the borrowed
Activity across threads, join result, and prior destruction inside OnUnload.
The app returns owned malloc bytes `WA:1`, restores them in a fresh process
and returns `WA:2`. A third run cancels while the worker is still attached:
destroy is refused, no guest teardown runs and the VM records one implicit
detach and zero surviving references/owners. This is not the serial media
or dynamic-loader path: no rendering, input, NDK/ART/Java framework or
arbitrary APK claim. Shared mode currently rejects ELF init/fini and resolves
only its explicitly listed imports in the fixed startup graph. The guest
uses a small JNI subset; host Java is not required. MSVC checks do not
establish native Windows JIT or device behavior.

For a packaged diagnostic, the same fixture runner accepts `--stage DIR`.
Use the QA first-party unsigned package generator with this exact ELF and
stage the result using `armr stage-apk --authorized-local-apk`. The new
library entry points `owned_worker_activity::{run_original,run_staged}`
return measured counts and both guest save byte arrays, not a game verdict.
`activity-abi/verify_staged_assets.py --worker --runner BIN --owned-stage DIR`
checks the genuine stage plus pre-entry refusals. The exact first-party
worker ELF and manifest, complete receipt and source-owned local hierarchy
are required; unused assets and APK signatures are not authenticated here.

### Owned shared primary media lane

The optional worker-JNI runtime now exposes `SharedActivity::load_with_media`
while retaining the existing no-media `load` route. This is one checked
startup ELF graph, one Machine, one live JavaVM and trusted owner-supplied
media adapter. Bionic worker import names are explicitly registered; an
owner may bind a fixed immutable native asset, and a pre-opened read-only
regular file to an exact guest name before Activity entry. These grants
never discover or open guest-selected ambient host files. Actual typed
AAPCS64 math dispatch preserves vector return registers.

Input and graphics have a **separate primary-only import domain**. Its exact
mapped RX SVC/RET pair and allocation receipt, actual primary TLS and
guarded SP are checked before and after every host service (including
control registers). Worker-side dispatch never has this domain. This
first scoped lane also requires no live guest worker owners at media
entry; it is same-session worker→primary rendering, not simultaneous
worker graphics. Media callbacks use the short exclusive Machine memory
gate, not a worker hook, and must never reenter guest execution or wait for
workers while holding it. Scope is trusted bounded offscreen fixture
media only. Primary queue identity, focus and lifecycle gate input;
pause/window loss clears pending gestures, queue teardown retires the
old capability, and failed callback completion stops the session.

C14 dependencies: A3 typed worker frame dispatch and exact frame
provenance including 3b42518, A2 secure code/memory receipts including
840e6d6, A5 exact looper API and owner-output peer 6f3098a plus the actual
instancing lane. Source overlay passed all native-activity Rust controls
(three test groups: VM ownership, disjoint poll output and primary import
remap/refusal) and strict Linux/MSVC cross-Clippy. The original owned
shared-media fixture is independently maintained in native/angle-ffi.
This source checkpoint has no arbitrary APK sandbox, Android framework,
simultaneous GPU worker, hardware speaker or Windows runtime claim.
