# Architecture

ARMR runs the native (C/C++) part of an Android game inside an ordinary
Windows process. There is no Android system image, emulator, or virtual
machine. The game's 64-bit ARM libraries are loaded as-is, their code is
recompiled to x64 on the fly, and every call they make out to "Android" lands
in a Windows implementation that ARMR provides.

```text
ArmrLauncher.exe (picker) ──spawns──▶ ArmrCtrEntryProbe.exe --game <id>
                                          │
         games/<id>.profile ──────────────┤  paths, package identity, driver
         games/<id>.compat  ──────────────┤  JNI return-value policy
         games/<id>.lua     ──────────────┤  lifecycle script (optional)
                                          ▼
 ┌──────────────────────────── one Windows process ───────────────────────────┐
 │  ELF64 loader ─▶ guest address space + heap ─▶ Dynarmic JIT (A64 → x64)     │
 │        │                                            │                       │
 │        ▼                                            ▼                       │
 │  import registry: every symbol the game imports resolves to a host function │
 │   ├─ bionic libc: files, threads, futexes, time, stdio, locale, math, TLS…  │
 │   ├─ dynamic linker: dlopen/dlsym across the game's own libraries           │
 │   ├─ JNI: JavaVM/JNIEnv with a compatibility object model (no real JVM)     │
 │   ├─ GLES 2/3 + EGL ─▶ ANGLE ─▶ Direct3D 11                                 │
 │   ├─ OpenSL ES: buffers are accepted and paced, then discarded (no sound)   │
 │   └─ assets, OBB and app storage mapped onto apps/<id>/{payload,data}       │
 │                                                                             │
 │  Win32 game window: title bar, aspect-fit viewport, fullscreen, input       │
 └─────────────────────────────────────────────────────────────────────────────┘
```

Source lives in `native-runtime/win/`:

| Area | Files |
| --- | --- |
| Entry points | `aarch64/ctr_entry_probe.cpp` (`--game` host), `aarch64/candy_entry_probe.cpp`, `../../launcher/main.cpp` |
| Profiles and scripts | `aarch64/game_profile.*`, `aarch64/game_script.cpp` (LuaJIT host) |
| Loading | `armr-elf`, `armr-runtime/src/elf/`, `dl.rs`, native adapters `aarch64/rust_elf.cpp` and `rust_dl.cpp` |
| Execution | `armr-runtime/src/cpu.rs`, `cpu/`, `profile.rs`, native adapters `aarch64/dynarmic_adapter.cpp` and `native_profile.cpp` |
| Memory | `armr-runtime/src/heap/`, `space.rs`, `arena.rs`, native adapter `aarch64/rust_memory.cpp` |
| libc | `../../crates/armr-runtime` (Rust: math, strings, formatting, stdio, locales, log, mappings, files, assets, time, process, signals, thread state, TLS, worker lifecycle and synchronization, linked through `aarch64/rust_modules.cpp`), `aarch64/native_workers.cpp` (host callbacks) and `bionic_jumps.cpp` |
| Imports | `armr-runtime/src/registry.rs`, `registry/trace.rs` and the callback adapter `aarch64/rust_registry.cpp` |
| Java/JNI | `armr-jni`, `armr-runtime/src/jni/` and `aarch64/guest_jni.cpp` |
| Graphics | `aarch64/native_gles.cpp` |
| Audio | `aarch64/native_opensles.cpp` and `armr-audio-host` |
| Window | `ui/game_window.cpp` |
| Host fast paths | `aarch64/host_inflate.*`, `pvz_inflate_host.cpp`, `candy_*_host.cpp` |

## Java compatibility classes

ABI 11 connects the host to `armr-jni` for JNI descriptors, modified UTF-8
and AArch64 variadic arguments. A guest NewStringUTF input is limited to
4,096 bytes. NewString accepts up to 4,096 UTF-16 code units, which may
require 12,288 bytes in canonical modified UTF-8. Embedded zero and
unpaired surrogate code units survive the conversion.

The live host uses `armr-runtime/src/jni/table.rs` to select the import
name for each JavaVM and JNIEnv slot, including unsupported calls. The
registry still assigns the actual stub addresses. The same directory
contains separate modules for Android classes. Static fields are looked up
by declaring class and name after validating the field ID and signature.
The Rust reference module writes the guest object header, class and payload
in one allocation.

ABI 12 adds Rust storage for byte, int and long arrays. Copies belong to
the underlying object identity, so a global alias can release a local
reference's copy. JNI_COMMIT copies back and keeps the buffer. JNI_ABORT
discards pending edits. Critical copies cover the entire array and write
a single jboolean to isCopy. Rust also tracks local frames and pending
exceptions per runtime and guest attachment.

ABI 13 moves object arrays into the Rust store. Each slot holds an
immutable snapshot with identity, type, method and string bytes. Repeated
initial values share one snapshot. The final slot release queues a check
for remaining local and global references. The host drains those checks
iteratively so deeply nested arrays do not recurse on the host stack.
Cycles survive until runtime shutdown.

ABI 14 puts the four local and global class and object tables in
`jni/handles.rs`. The compatibility runtime uses one class loader and
interns class identities until shutdown. The real JVM backend keeps its
own loader semantics. Object identity counts track local and global
aliases separately from references held by array slots. Releasing an
attachment no longer scans every local and global object.

A deleted local compatibility
handle keeps its guest memory pinned until shutdown. Recovering an inline
class transfers the block back to the live table so teardown releases it
once.

ABI 15 gives methods and fields separate Rust tables in `jni/members.rs`.
Their keys contain the declaring class identity, static flag, name and
signature. Names and signatures remain byte strings to preserve modified
UTF-8. Reflection and ordinary lookup share the same guest IDs. The
tables allocate those IDs from the guest heap and release them at VM
shutdown. C++ copies the selected record for dispatch under the JNI lock.

ABI 16 replaces the native record pointers and their destructor callbacks
with Rust-owned class names, method IDs and object contents in
`jni/payload.rs`. Text belongs to object identity. Mutating a builder
through a global reference updates its local aliases and any array slots
holding that identity. Once no handles or array slots remain, Rust drops
the text. Native dispatchers copy the data they need while under the JNI
lock. The StringBuilder and StringBuffer append handlers encode Java
characters as UTF-16 units in modified UTF-8, including embedded zero.

ABI 17 dispatches selected framework methods in `jni/dispatch.rs`. It
looks up the member ID, matches the class, signature and JNI call kind,
and reads general arguments through the guest address space. Unmatched
calls continue through the remaining host handlers. Matched calls report
invalid arguments to the guest-call boundary.

The Integer and Long handlers preserve signed values and Java narrowing
rules. Uri.encode converts Java UTF-16 to UTF-8 before percent encoding.
Intent getters without extras return the supplied default. File and
StatFs report the mounted volume's byte and block counts using statvfs.
An empty compatibility path selects the guest data mount.

ABI 18 replaces the desktop JVM adapter with `jni/desktop.rs` and
`desktop_abi.rs`. Only the desktop smoke test starts a JVM. It loads a
host-selected JDK by absolute path. The guest receives opaque handles,
and Rust checks thread ownership, call shape and receiver type before a
Java call. Each method ID holds a global reference to its declaring
class until deletion. Only threads attached by the bridge are detached
by it. Shutdown requires the creator thread and empty handle tables.
The backend supports zero-argument object calls and zero-argument
instance void calls. It does not execute Android bytecode.

ABI 19 decodes guest native methods in `armr-jni/src/native.rs` before
taking the host JNI lock. The host rechecks the class reference under
the lock and commits the batch to `jni/natives.rs`. Duplicate keys,
malformed descriptors, null or unaligned PCs and capacity errors leave
existing registrations intact. The registry returns guest addresses
only. It checks handle generations, while the CPU session handles
execution. The portable NativeActivity driver additionally binds
registrations to executable mapping identities.

ABI 20 shares the portable NewString and NewStringUTF input readers
with the live runtime. The compatibility path defers validation of
short modified UTF-8 inputs until the first read. Rust checks local
ownership, resolves global aliases and pins each character copy until
the matching release or shutdown. A release must match the original
object and encoding. The compatibility exception-message fallback
uses a null UTF reference for both acquisition and release. String
contents are no longer printed when a guest requests a copy.

ABI 21 supplies the current attachment to Rust member dispatch.
Local object arguments must belong to that attachment. String.equals
compares string contents, and length and hashCode use UTF-16 code units.
Injected MotionEvent data lives alongside object payloads. Each copy
has its own identity and remains usable after the original reference
is deleted. The single-contact model returns the supplied event time
for both down and event time. Transformations are still unsupported.

ABI 22 returns typed objects and int arrays from the Rust dispatcher.
InputDevice and MotionRange use ordinary object payloads for their ID
and axis. The single touchscreen reports the same ID and source as
MotionEvent. Only its X and Y ranges are available, using the logical
DisplayMetrics dimensions. Queries for an unknown device, mismatched
source or unsupported axis return null.

SharedPreferences uses the ABI 22 object reply for named files and
editors. Committed values are scoped to one runtime and preference file.
Editor aliases share a pending change set until apply or commit. Clear
runs before all pending writes, and a null string removes the key. A
single typed value per key prevents stale values from another type.
The compatibility implementation supports int, long, boolean and string.
It returns the supplied default for missing or mismatched types. Commit
acknowledges the in-memory update only. There is no disk persistence.

The Rust JNI policy parser appends each .compat file only after validating
all its rules. Earlier matches win. If no rule matches, the host consults
the profile's Lua handlers. During a handler, ctx.file_size(path) looks up
a regular file under a guest mount and returns nil for an inaccessible path.
ctx.set_longs(ref, ...) writes one to sixteen values to the start of a
long array and returns false if the reference or capacity is invalid.
These functions expire when the handler returns.

## CPU sessions and import dispatch

ABI 10 separates registry ownership from implementation of the registered
handlers. Rust allocates symbols and builds the AArch64 service stubs for
all callable imports. Data symbols do not consume an immediate. The host
seals the registry before execution. The journal tracks 64 dispatches by
sequence number, so a delayed completion cannot overwrite a newer call.
JNI histories are local to the calling host thread. The native adapter
retains the C++ handlers that still use `std::function`.

Rust stages integer and vector registers independently, aligns spilled
arguments on the guest stack and clears reused stack space within the
allocation. It drives execution slices, counts ticks, assigns exclusive
monitor processors, samples PCs and checks data transfers. Fast heap
reads check access permissions before supplying demand-zero bytes.
The low compatibility window and synthetic return address apply only to
data reads. Low writes are discarded, while the return address is read-only.

The Rust profile owns initializer and finalizer order and caches separate
sessions for attached calls and guest callbacks. A nested call uses a
temporary session while the outer session is busy. Detach removes both
cache entries. A running call retains its native handle until it returns.

`armr_cpu.h` connects these services to Dynarmic. Native code still sets up
the JIT, installs breakpoints, delivers register snapshots and memory
watch metadata, samples host threads and invokes the host's JNI and loader
callbacks. Optional build-specific diagnostic breakpoints live in
`games/ctr.diagnostics.cpp`. They install on the owning thread and track
installation on the session itself.

## ELF loading and libdl

ABI 8 exposes reference-counted ELF images. The native profile keeps stable
metadata views. Rust owns the bytes, permissions and dependency graph.
`armr-elf` validates load segments, symbols and relocations before the runtime
publishes an image. Guest writes must fit one writable segment and avoid
GNU RELRO pages. Substitutions require a settled graph and a matching
instruction pair inside an executable segment.

Sibling loading is limited to the canonical root directory. Failed loads
restore the previous dependency list and guest address cursor. System
imports come from the host registry. The supported Android versioned
contract is `LIBC` from configured libc, libdl and libm providers.
Guest providers resolve versioned exports by library and version.

The loader tracks handle references, per-thread errors and constructor
ownership. Guest constructors and program-header callbacks run without
the loader mutex. Iteration snapshots the visible images in root-first
order. A failed constructor leaves the affected modules unavailable.

## Guest memory

ABI 7 gives each runtime an opaque Rust heap. Guest addresses remain
integers. The native owner destroys the heap after the CPU sessions stop.
Checked reads share a lock. Writes, protection changes and page replacement
hold the exclusive lock. A cached range is valid only for its owning heap,
generation and access direction.

An AVL tree stores free ranges by address and tracks the largest available
range in each subtree. Delayed frees enter the tree only after leaving the
quarantine. Allocation and mapping metadata live separately from the
OS reservation. Mappings receive page alignment without malloc padding.
The address space accepts committed ranges outside active allocations
for compatibility. Writes that touch a live malloc or pinned block must
fit inside a single allocation. The fallback can only write free or mapped
ranges. Both paths check guest permissions. The host delegates addresses
outside the arena to the ELF module set.

Direct JIT entries cover committed pages with unrestricted read and write
access. Protecting even one byte clears the corresponding page entry.
A direct arena keeps host pages mapped on discard and zeroes their contents.
Heap watches and private file views preclude direct access.

## Guest process and thread services

ABI version 6 gives the guest host opaque Rust handles for attachments,
pthread keys and timers. The main runtime registers 473 of 999 imports
through the Rust table. Standalone fixtures register subsets of the same
table in their original slot order.

* Each runtime owns its environment, passwd record and syscall counts.
  Lua seeds that guest's environment through the runtime handle. Guest
  `getenv` never consults host variables. The raw file paths use the same
  mounted descriptors as the libc entry points. Process reads can copy
  only between checked guest ranges in the calling process.
* Each attachment has a guest ID, errno slot and stack guard. The native
  thread name is restored on detach. Signal masks and alternate stacks
  are per attachment, while dispositions are shared. Signal delivery is
  unsupported. A signal-zero pthread probe checks for a live attachment.
* TLS values are keyed by guest storage. A pending destructor remains
  queued until the guest executor acknowledges completion. C++ objects
  are destroyed in reverse registration order before up to four passes
  over pthread keys. Guest process exit skips these callbacks.
* ABI 9 connects the Rust worker registry to the native session factory.
  Rust owns host threads, guest storage, join and detach claims, cancellation
  and reaping. The native adapter attaches JNI and timers and samples the
  active CPU sessions. Guest scheduling requests do not change host priorities.
  Guest stack queries report the calling session's stack. Stack allocation
  remains a session setting.
* Rust owns mutexes, read-write locks, semaphores and condition and futex
  queues. Registration and unlocking share the domain lock. A condition
  signal selects a registered waiter and expires if there is none. Closing
  a process wakes blocked workers and prevents late waits. The low-address
  compatibility path is limited to unmapped addresses below 64 KiB.
* Guest qsort and bsearch reuse one native comparator session per operation.
  Heap sort is the default. The partition option and timing counters remain
  available to the host.
* The time module uses `armr-platform` clocks and calendar conversion,
  plus the `armr-bionic` LP64 calendar codec. Rust validates requests,
  owns per-thread calendar buffers and records sleep telemetry.
  `native_timer.cpp` provides the selected native timer, capability
  probe, and callbacks for the existing host fixtures. Only a successful
  nanosleep publishes its original requested duration to the registry.

Guest CFI validation needs type metadata that this runtime does not
provide. Calls to the three CFI hooks stop with a diagnostic. Unsupported
process controls and signal operations do not change host policy.
Calendar text supports common English directives, without localized
time-zone names. Real game compatibility remains unverified.

## Guest files and assets

Rust owns the guest descriptor table in `crates/armr-runtime/src/files/`.
Guest imports, Android assets, stdio and file mappings use it directly.
JNI and native syscall forwarding use the adapter in `rust_files.h`.
Each mount holds a directory capability. Operations resolve relative to
that directory and check the mount permissions before making changes.
Copies of a descriptor share its cursor. A mapping retains the open file
even when the guest closes and reuses the descriptor.

Linux can map a read-only package directly into unpinned guest mapping
pages. Keep package files unchanged while a game runs. A truncated backing
file can fault on a later page access. Mutable files, direct JIT page tables
and Windows use bounded transfers into guest memory. Shared writable
mappings synchronize on `msync`, unmap and shutdown.

## Key ideas

**Native code only.** Most Android games keep their engine in native
libraries and use Java only as glue (lifecycle callbacks, a few platform
queries). ARMR runs the native libraries and fakes the Java side: `guest_jni`
hands the game a `JNIEnv` whose classes, methods, and objects are synthesized
on demand. Calls nothing has taught it to answer fail closed, unless a
per-game `.compat` file supplies a return value.

**Fail closed.** An unknown import, JNI method, or GL entry point stops the
run with an exact diagnostic instead of returning garbage. Most compatibility
work is reading that diagnostic and implementing the missing piece.

**Profiles, not hardcoded games.** A game is described by data in `games/`:
a `.profile` manifest (paths, package identity, engine driver), an optional
`.compat` JNI policy, and an optional Lua script that drives the lifecycle
(which exports to call in which order, frame loop, input). Adding a title on
an engine ARMR already drives is a data change. See
[ADDING-GAMES.md](ADDING-GAMES.md).

**Exact-version host fast paths.** Some hot guest routines (zlib inflate,
libvorbis decoding, libwebp 1.0.3, a per-byte stream loop) run far faster as
host code. Each fast path checks the exact instruction signature of the
routine it replaces and refuses to engage on any mismatch, so a game update
falls back to the slow-but-correct guest path instead of misbehaving.

## Limits

- **Per-game work.** Each game needs its lifecycle understood, and its
  scripts reference offsets inside that exact game version. A game update can
  break a profile.
- **No Google Play Services.** Sign-in, billing, and device attestation do
  not exist, so online and anti-cheat-protected games will not work.
- **No sound.** The OpenSL ES layer drives the game's audio callbacks at the
  right pace but does not yet hand samples to a Windows audio device.
- **Performance.** The JIT runs every guest load/store through a checked
  memory callback. Loading-heavy games spend minutes in startup, and some
  have multi-second hitches. A direct page-table mode that skips the
  callback exists only in the Candy host (`-DirectHeapPageTable`) and is not
  yet the default.
- **Single input path.** Pointer input is queued and delivered between guest
  calls, never reentrantly, so long guest calls delay input.
