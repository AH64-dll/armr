# A3 source-parity inventory (partial, not release acceptance)

Original paths below are in `native-runtime/win/aarch64/` at baseline
`04f69c42d58ae35ebb3c7e4ce8acbda1dca6e7b5`; a unit covers its tracked .cpp
and .h where present. This is the A3 lane's disposition for the lead's
canonical migration ledger. Partial = actual subset implemented with scoped
Linux evidence, **not** equivalent whole source unit; open = retained legacy
only or pending prerequisite, not a successful Rust substitution.

| Original unit | Rust location and partial implementation evidence | Remaining parity / blocker |
|---|---|---|
| bionic_assets | assets.rs; assets fixture checks manager ownership, independent file positions, read/seek/length, guest read-only pinned buffers | fromJava requires lane5 real JNI provenance, compressed/large asset streaming, old title path conventions |
| bionic_atexit | atexit.rs; 24 exact frozen C++ differential trace records, retry/discard | thread-local __cxa_thread_atexit_impl and invoking all destructors from runtime lifecycle |
| bionic_dynamic_loader | lane2 ELF loader/namespace; cross-lane ownership | full dynamic loader parity with authorized module graph, no arbitrary dlopen host paths |
| bionic_files | fd.rs, grants.rs, stat.rs, directories.rs, retained-handle platform backend; actual regular and directory create/stat/read/write/seek/dup/locks/remove/rename/iteration, pinned dirent, opaque DIR, virtual shadow protections, actual native ELF directory imports, random device | link/symlink/readlink, openat-style path-relative FDs, aliases/read_chk, pipes, virtual proc/sys data, append, file-backed MAP_SHARED, statfs/statvfs, modes/timestamps, full Windows/legacy game runtime parity |
| bionic_format | format.rs; six checked direct/va_list buffer format imports with GPR/vector/stack args, bounded C-locale numeric/byte fields, atomic output/cursor publication and real native ELF | printf/log/FILE sinks, asprintf/vasprintf allocation, scanf, unsupported conversions, full locale/FPCR and Windows behavior |
| bionic_jumps | open | full saved AArch64 registers, SP, FP and staged native execution non-local return; validate restoration against original assembly fixtures |
| bionic_locales | strings.rs ASCII C-locale strcasecmp subset | locale objects, conversion and classification, C locale tables, wide/UTF multibyte, per-thread locale |
| bionic_log | open | Android/systems logging through bounded/redacted diagnostics, typed formatting |
| bionic_mappings | mappings.rs, core bounded guest pages; actual anonymous and granted-file MAP_PRIVATE snapshot, aligned offsets/partial EOF, bounded staging, discard and descriptor/cursor ownership | original MAP_SHARED writeback/coherence, stack and fixed flags, raw mapping syscall routing, beyond-EOF SIGBUS, native Windows |
| bionic_math | math.rs; 52 scoped numerical imports with actual typed vector/scalar returns, checked output pointers, exact bit scaling/decomposition and native ELF | nondefault FPCR, FP exception/FPSR parity, complete Android libm/NaN payload/Windows comparison |
| bionic_memory | core checked GuestHeap + alloc.rs, actual bounded heap and pinned objects; same-owned allocation take for lifecycle saved state | remaining legacy allocation/address policy, full runtime parity and Windows |
| bionic_memory_ops | memops.rs, strings.rs; checked byte copies/set/compare/search | remaining libc/fortify paths, wider coverage and performance equivalence |
| bionic_numbers | numbers.rs; checked C-locale LP64 narrow/wide integer parsing/endptr/errno/range/ASCII, independent 2,286 libc comparisons | floating-point conversion/returns, locale-specific parsing and div aggregate ABI |
| bionic_process | environment.rs, lib.rs, memory.rs; real process-local env, pid, auxv/page query, syscall 98 private futex | putenv pointer alias/environ, explicit exit/abort lifecycle, other syscall implementations, accurate resource/CPU/prctl/thread identities, no fabricated security values |
| bionic_properties | properties.rs; checked __system_property_get for actual ARM64 guest ABI and ARMR product identity | Android API/release, security flags and integrity/device certification not established; no fabricated values and no GMS privilege or certification claims |
| bionic_random | random.rs; OS entropy descriptor + deterministic integer rand streams, typed drand48 shared PRNG stream | actual baseline full PRNG differential; corrected signed mrand48 result noted |
| bionic_runtime | partial shared Services; real ELF→Dynarmic→named imports, shared Broker | full all-module registration, runtime lifecycle/teardown/quiescence, packaging; lead coordination |
| bionic_signals | signals.rs; actual 64-bit sets, masks, alt-stack and action ABI, exact target presence receipt, native inherited mask; 457 matched + 8 intended POSIX-corrected baseline rows independently | actual guest signal delivery/interruption not implemented (predecessor also explicitly refuses), no host signals or fake delivery |
| bionic_stdio | stdio.rs; actual 22 checked descriptor-backed unbuffered FILE-style operations, cursor/EOF/ownership, stale descriptor reuse refusal | native FILE layout and __sF/stdin/out/err symbols, buffer/append, format/scan/varargs, remaining offsets and Windows |
| bionic_sync | sync.rs/futex.rs/workers/once.rs; real mutex/condition/semaphore/rwlocks, actual native two-worker futex wait/wake, stack-preserving pthread_once and Stop | broader POSIX attrs/foreign inline mutex ABI, full deadlock/callback handling and original thread fixture/Windows parity, wall-clock timeout semantics |
| bionic_thread_state | tls.rs/memory.rs; pinned errno, exact process MappingKey+guard, logical IDs and call lease, scoped static calendar storage, optional checked worker extension lifecycle | full native thread naming/priority/affinity, all Java-thread lifecycle scenarios, Windows/runtime native app parity |
| bionic_threads | workers.rs; actual guest pthread_create/join/detach/exit/attrs/TLS destructors/once, shared CPU native scheduler, Stop and join cycle defense, inherited mask, checked ThreadHooks; lane5 actual two-worker JavaVM scoped fixture | broader pthread scheduling/attrs/sort, complete JNI lifecycle and application compatibility, simultaneous guest CPU execution and native Windows runtime |
| bionic_time | actual host clock/timespec/timeval/Stop, numeric 56-byte UTC/localtime/gmtime/mktime/timegm and thread-owned pin cleanup; 2,400 libc differential, native worker calendar import; Windows precise clock Mincore link fix | strftime/strptime/locale/timezone full parity, native Windows calendar and high-resolution waitable timer/telemetry parity |
| bionic_tls | tls.rs/workers.rs; actual per-thread key state, real bounded guest destructor invocation before thread detach, exact mapping and scope; static startup ELF TLS template native worker proof | general dynamic TLS/DTV/TLSDESC, key deletion/reschedule edge-case equivalence, original full thread tests and native Windows |
| host_inflate.h | open | preserve exact validated input/output and status contracts; native dependency provenance; no unvalidated fast path |
| pvz_inflate_host | open | same, owned synthetic compressed test data only; no protected payload |
| candy_rapidjson_host | open | ABI/layout/formatted parse parity; signature-gated dispatch and lawful fixture, no game offsets evidence |
| candy_vorbis_host | open | licensed native Vorbis decoder ABI and sound buffers; synthetic audio only, media lane coordination |
| candy_webp_host | open | licensed WebP decode ABI and exact dispatch signature, owned image fixture |
| candy_webp_103_shim.cpp | open | retain pinned predecessor while safe decoder/ABI provenance and parity evaluated |

Cross-lane integration: lane2 owns core guest heap and anonymous mappings
used by armr-bionic alloc.rs/mappings.rs; lane2 loader resolves actual
immutable RX service cells from imports.rs. Lane5 owns legitimate JNI
reference/NativeActivity integration and must provide approved asset manager
provenance. Lane1 owns integration, session Stop/worker cancellation and
route from APK assets to granted files. Full Windows MSVC target typecheck
is not a linked Windows executable, device runtime or GUI gameplay result.
No protected files, secrets, game traces or Stage B feature claims.

Subsequent integer number slice: numbers.rs ports LP64 signed/unsigned
strtol/strtoll/strtoul/strtoull, 32-bit-wide signed wcstol/wcstoll,
atoi/atol/atoll and ASCII classification. Explicit C-locale byte/32-bit
wide prefix/whitespace rules, 1 MiB scan bound, exact endptr and ERANGE
clamping; fixture tests sign, oct/hex, missing digits and overflow. FP,
locale variants, signed div aggregate, and full multibyte remain open.

C4 thread-runtime slice: optional workers.rs now owns real pthread_create,
pthread_join, pthread_detach and pthread_exit on the multi-worker Dynarmic
Machine. Admits start/destructor callbacks only from the linked ELF
CodeMap, proves actual RX import/return cells, allocates separate guarded
guest stacks and non-reused errno/TLS blocks, attaches native CPU on its
own OS worker, gates admission until pthread_t is written, keeps joinable
storage until join, and runs bounded TLS destructors through real guest
callbacks. Stop interrupts native slices and waits, drains detached
workers and ongoing host dispatches, and checks memory ownership before
cleanup. Seven native ARM64 guest scenarios prove create/join with actual
return data, explicit pthread_exit, genuine TLS destructor write before
join, detached drain, live guest-loop cancellation, rejection of RX import
cell as a worker function and reciprocal native guest joins producing
EDEADLK rather than deadlock. Remaining worker gaps: real JNI attach/detach
hooks, pthread attributes/once/rwlocks, thread names, affinity/scheduling
and complete legacy game/runtime integration. Explicit scheduler uses a
configurable checked guest arena, not a general Java-capable APK runtime.

Worker attributes follow-up: real 56-byte Android LP64 attr objects with
allocation-identity ownership, init/destroy, detach state, requested
bounded stack size, getstack and active-worker getattr_np. Actual native
guest infinite-loop worker created with detached attribute and 16 KiB
stack (under 64 KiB configured maximum), both guard pages verified,
join rejected and shutdown releases thread memory. Explicitly reject
foreign non-owned attr objects and caller-supplied stack addresses; root
main getattr_np still needs registered main-stack metadata. Scheduling
attributes are not silently treated as applied.

C5 independent rwlock slice: seven pthread_rwlock entrypoints use the
same bounded checked synchronization registry and allocation identity,
with shared read ownership/recursion, writer exclusion and priority,
wrong-owner refusal, busy destroy and session Stop. Existing-reader
recursive acquisition remains allowed while a writer waits, avoiding
the predecessor's self-deadlock; writer-side recursive/upgrade returns
EDEADLK. Linux shared host-worker fixture verifies multiple readers,
real waiting writer, ownership, exclusion and destroyed-object refusal.
Foreign inline objects, pshared attrs and native Windows remain open.

C5 stdio slice: 22 callable unbuffered FILE-style imports with opaque
stream tokens (not host FILE pointers), actual scoped descriptor-backed
fopen/fdopen/fclose, read/write/fgets/fgetc/fputc/fputs,
seek/tell/rewind, flush with no pending user-space buffer, eof/error
state and fileno. Read/write return complete element counts; reads
stop at EOF and preserve FD position, stale/reused numeric descriptors
cannot redirect an old stream. Linux real file fixture verifies newline
fgets, partial element read with EOF, seek/rewind, real modified file
contents, and stale descriptor reuse rejection. Remaining gaps:
native bionic FILE memory layout, __sF/stdin/out/err data-symbol
binding, host log sink, buffering/append, formatted and scanning
varargs, fgetpos/fsetpos, Windows runtime.

C5 pthread_once: actual stack-preserving nested guest callback on its
own paused Processor via dispatch_frame; exact guarded SP and CodeMap
provenance, same return SP and gate, suspended registers preserved,
bounded recursion, per-allocation initializer owner and Stop-aware
waiters. Control word transitions 0→1→2 only on normal native callback
return, or 0 on failure/exit with waiting workers released. Two actual
native guest workers share a once control and both retain live stack
sentinels while only one initializer updates shared memory; a separate
actual faulting initializer resets the control and a second worker
successfully retries. Host-level dispatch without the paused stack
frame cannot silently execute it and returns FrameRequired.

Static ELF TLS follow-up: optional ThreadRuntime::new_with_tls receives the
exact StaticTls paired with core link_static_tls's ModuleSet (2184981),
maps a fresh initialized/zero-filled block for every real spawned worker,
keeps the first 64-byte Bionic TLS prefix/errno/guard contract, aligns
worker slots and guarded stacks after full TLS span, and validates the
entire block's MappingKey before join/detached/Stop reclamation. Actual
owned ELF fixture with PT_TLS and R_AARCH64_TLS_TPREL64 (4 KiB alignment,
8 KiB zero span) makes two guest-created AArch64 workers read/increment
private TLS using TPIDR_EL0. Both return 42 from their independent seed 41,
main thread stays 41, joined full blocks become unmapped. This is
startup initial-exec TLS only, not a generic dynamic TLS vector or later
dlopen TLS, nor Java worker attachment.

Import ownership follow-up: a sealed bionic Imports table installs once in
its authoritative process map. Every named SVC validates its full-region
MappingKey, exact RX permissions and selected SVC/RET bytes. Independent
byte-identical maps, stale remaps, writable/non-RX tables and duplicate
installations refuse rather than invoking a host service from wrong scope.

Granted-file mapping slice: mmap/mmap64 admit actual regular readable
FDs for MAP_PRIVATE snapshots, checked aligned offset, page-rounded
bounded length (64 MiB per in-flight session snapshot), final partial
EOF page zero-fill and refusal of pages wholly beyond EOF. Stage bytes
with positioned reads outside the process-wide memory lock; retain the
original open-file description during read and never advance shared FD
cursor. Private guest writes are not written back; MADV_DONTNEED restores
the saved image. Descriptor grants authorize data only, not execution.
Actual Linux file controls verify serial and shared import path, FD cursor,
byte positions/EOF, close/reuse, no writeback, restore, denied executable
mapping, refused MAP_SHARED and Stop. The original bionic_mappings.cpp
supports a file-backed MAP_SHARED snapshot and munmap flush, so this is a
useful supported subset/extension rather than that baseline equivalence:
MAP_SHARED writeback/coherence, fixed-address and grow-down stack flags,
raw mapping syscalls, and SIGBUS beyond EOF remain outstanding. Native
Windows execution remains unverified.

Thread-storage owner follow-up (requires core 8ba572d): real Services
attachment binds the thread registry to one AddressSpace owner for its
entire lifetime, even if its first allocation has since been freed or all
threads detached. Each invocation and scheduler/once path validates its
thread's exact MappingKey rather than trusting numeric allocation IDs
shared by independent maps. Stack guard entropy is generated outside any
shared guest memory write lock. Cross-process byte-identical TLS,
foreign attach at different address and foreign rebind after final
thread detach are refused without modifying foreign bytes. Same-session
reattach at a new allocation after detach still works. Raw fixture-only
call/call_shared do not authorize named CPU dispatch.


Read-only guest property subset: `__system_property_get` reports the actual
ARM64 guest ABI and ARMR-branded identity, preserves bounded C-string
contract including empty value for unknown keys, and performs a whole
value+terminator checked write. The predecessor's unverified Android 15 /
SDK35 / ro.secure / ro.debuggable claims are intentionally not simulated.
No fingerprint, verification/boot state, Google services, host environment
or borrowed device identity is exposed by the property registry. Checked
Linux fixture proves seven admitted identities, unknown/protected/unverified
keys return empty, and malformed input/output faults without partial bytes.
This improves property ABI coverage but is not an Android SDK-level or
Play certification claim.

Calendar slice: actual `gmtime`, `gmtime_r`, `localtime`, `localtime_r`,
`mktime`, `timegm` use numeric Android LP64 56-byte `struct tm`, with
checked signed proleptic Gregorian UTC conversion and real host local
calendar/time-zone/DST conversion. Guest fields normalize before native
conversion; time_t=-1 can be valid; no host tz-name pointer crosses the
boundary (matching predecessor's null `tm_zone`). Native timezone work
runs after staging guest input, outside the process-wide memory write
lock. Single-region output uses its exact MappingKey so unrelated maps
remain valid and remapped output is refused; cross-page output uses a
conservative generation check. gmtime/localtime share a per-thread
pinned heap result (not guest-freeable), released at `Services::detach_*`
before worker TLS and stack are freed. Raw registry-only `Threads.detach`
now refuses mapped real threads; production must call the validated
Services detach path. Failed cleanup is fatal, not successful detach.
Linux actual fixture verifies ABI bytes, runtime pin ownership, separate
thread results, local offset, normalization, valid -1/errno, target
permission/overflow faults, static return and final detach. An actual
native guest-created worker executes gmtime through its SVC and returns
`tm_year=100`, with its previously mapped static result reclaimed before
join. Independently checkable glibc differential covers 1,200 UTC
conversions plus 1,200 dirty-field timegm normalizations; complete
platform fixtures also pass in UTC and America/New_York test settings.
Windows x64 MSVC calendar adapter uses UCRT's actual local conversions
with checked narrower 1970–3000 range, and is cross-compiled/linted only;
it has not reproduced the predecessor's pre-epoch FileTime local range
on Windows. `strftime`, `strptime`, full locale handling, difftime FP
return, and native Windows testing remain open.

Signal metadata slice: baseline `bionic_signals` 10 imports now perform
checked real guest 64-bit sigsets, per-logical-thread blocked masks and
24-byte alternate-stack metadata, process-scoped 32-byte action records,
and attached pthread_t presence queries. Actions remain opaque guest
bytes, never native function pointers. Actual native guest-created worker
inherits parent's mask and changes only its own mask; alternate stack is
not inherited. `pthread_sigmask` returns the correct pthread error number
(no errno mutation) and SIGKILL/SIGSTOP cannot be blocked/caught, unlike
some predecessor metadata shortcuts. Alternate-stack enable checks whole
readable/writable guest range, not just endpoints; invalid previous-output
write leaves metadata unchanged. `pthread_kill(...,0)` checks attached
logical storage; every nonzero supported-number signal returns ENOTSUP
for explicit lack of delivery, matching predecessor's boundary. This does
not implement actual signal delivery or interrupt a guest instruction, and
never dispatches signals to the host. Linux metadata + real inherited-mask
native guest fixture verify thread isolation and refusal paths; native
Windows execution remains unverified.

Opt-in first-party runtime thread hooks: `ThreadRuntime::new_with_hooks`
can admit an independent checked SVC domain without broadening Bionic
imports. Existing constructors have no hooks. The trusted scheduler calls
`ThreadHooks::admit` for the actual mapped logical worker (initially VM
detached by contract) before spawn, uses `dispatch_frame` for its exact
paused native SVC (Bionic WrongSite only, checked RX instruction, original
SVC MappingKey, attached thread lease, TP and guarded SP before/after),
and calls `finish` exactly once after successfully admitted worker exit,
Stop, fault or spawn failure, before Bionic teardown and storage release.
Hook implementation must separately prove its own live call-cell receipt,
return None only without side effects, not run the CPU or hold map locks
across waits, and transactionally rollback failed admission. Caller still
owns externally admitted main-thread hook lifecycle. Cleanup failure or
admission panic keeps stale-able storage and stops the session; repeat
shutdown cannot report false success. An actual native guest fixture
exercises a distinct verified extension SVC returning 42, refusal of an
identical unadmitted site, Stop, rejected admission, and explicit failed
finish with retained storage and terminal shutdown. This is an extension
contract fixture only, not itself JavaVM/JNI compatibility; lane5 owns the
actual JNI VM/env/ref implementation and independently admitted stubs.

Signal target receipt follow-up: actual serial/shared `pthread_kill`
presence query also verifies the target's original TLS MappingKey and
writable live range, not merely the registry's numeric pthread_t. A
synthetic same-address target remap is absent (ESRCH) and replacement
bytes untouched; invalid signal numbers retain EINVAL ordering. No host
signal delivery was added.

Host lifecycle allocation take (core 7e71bee): trusted `Services::take_guest_allocation`
uses the same checked guest heap as actual malloc/calloc/free, copies a caller-bounded
range only from the exact live nonpinned allocation base in its owning map, then
releases it on success. Interior, oversized, foreign/stale or pinned allocations
do not return any bytes or free storage. Intended for an actual NativeActivity
saved-state transfer, not a general guest pointer/host memory bridge; the lifecycle
caller must enforce its own saved-state byte cap and short map ownership.


C10 directory capability integration: retained-handle host operations now
route through actual `mkdir`, `unlink`, `rmdir`, `remove`, `rename`,
`opendir`, `readdir`/`readdir64`, `rewinddir`, `closedir`, and directory
stat/access. Writable mounts alone authorize mutations; exact file grants,
mount roots and their protected namespace ancestors cannot be replaced or
removed, cross-mount rename is EXDEV. Windows equivalent-name aliases are
refused from protected virtual namespace fallback; direct overlay entries
reflect granted nodes, not hidden parent entries. Host traversal never
uses ambient paths, refuses symlink/reparse/hardlink mutation, and requires
a dedicated owner root not moved by untrusted host processes. Actual
bounded directory enumeration includes virtual dot/dotdot without parent
access, sorted snapshot, per-owner gate for Windows restart/continuation
and independent Linux directory description. Up to 4,096 entries per list,
128 open streams and 16,384 retained entries per session; one in-flight
directory snapshot staged outside the guest memory broker. DIR* is a
nonreused opaque token; readdir returns pinned Android LP64 280-byte
`dirent64` buffer with original mapping identity, full write then cursor
advance, EOF preserves errno, close unpins and stale token reuse is refused.
Linux actual host directory fixture and Bionic serial/shared checks
(overlay, protected root/ancestor/read-only, relpath rejection, type/errno,
real rename/content, dirent/readdir/rewind/close, invalid free and stale
handle) passed. An original AArch64 ELF executes seven actual relocated
host calls mkdir/opendir/readdir×4/closedir, reads the native dirent bytes
`cache`, and verifies the guest pinned buffer is released after close.
Windows retained NT handle mutation/list and ordinal alias source cross
Clippy pass; actual Windows C10 directory execution is pending and no
Windows filesystem behavior is claimed from the Linux run. Directory
FD/openat, virtual intermediate nonexistent dirs, chmod/chown timestamps,
live-vs-snapshot directory coherence and links remain unsupported.


C11 recovered typed math: 52 names incl predecessor math, difftime and
drand48, under default guest FPCR only. Scalar-only route explicitly rejects
typed imports. Mutable register frame returns low f32/f64 in V0 and preserves
non-result registers/FPSR as predecessor. Exact signed LP64 exponent handling
uses integer normalization and tie-even subnormal scaling; difftime computes
signed subtraction before rounding. All guest pointer outputs preflight
together. Shared route retains a real TLS lease and conservative mapping
generation check across host math, with no host pointer passed or guest map
lock held during computation. Reconstructed source (not lost-SHA identity)
passed Linux optimized 66/66 including real ELF pow/sqrtf/frexp, 585 fixed
host libm comparisons and independently 2,785 exact scoped comparisons
(NaN class not payload). Native worker baseline tests passed; native Windows
and nondefault FP environment remain unverified.

C12 bounded byte formatting: sprintf/snprintf/vsprintf/vsnprintf and
__vsprintf_chk/__vsnprintf_chk decode actual AAPCS64 general/vector/stack
values or 32-byte va_list with checked offsets and bounded memory. 64 KiB
format/result and 4 KiB fields; C-locale byte characters/strings, integer
lengths and decimal FP f/e/g (default FPCR). Truncation respects snprintf's
full-count and zero-size behavior, including null destination at size zero.
Fortify checks object bounds. Unsupported %n/%m/wide/long-double/hex-float/
positional conversions fail explicitly. Output and consumed va_list cursor
are preflighted and written together, overlap refused; shared path stages
reads via generation-checked short views and publishes only in the unchanged
mapping generation. Original ARM64 mixed argument ELF truly executes
snprintf and returns the count. Fixed libc differential covers 95 exact
float rows and one documented host-specific %#.4G rounding-boundary
difference at 9999.5 (our 1.000E+04 retains requested significant digits;
glibc 1.E+04). No host variadic call uses guest formats; no printf/log sink,
allocated output/scanf, broad locale/FPCR or native Windows parity claim.


C11/C12 follow-up: exact math destination receipts permit unrelated guest
mapping activity during pure math or same-allocation pointer updates, while
refusing same-address remap. A native guest worker and nested pthread_once
initializer each execute pow through the actual mutable typed frame and
preserve the parent's live stack sentinel. Independently authored
`tests/reference/format_guest.c` is freestanding AArch64 C with real
compiler-generated va_start/va_list register saves and spills. It calls
vsnprintf with seven integers, nine doubles, and one final string pointer;
`examples/format_guest.rs` executes its compiled ELF through the actual
owned CPU and checks exact bytes/count, canary and restored SP. To reproduce
with a trusted Clang + LLD and the project's verified native JIT in the link
and loader paths:

```sh
clang --target=aarch64-linux-android -O1 -fPIC -shared -nostdlib \
  -fno-stack-protector -fno-builtin -fuse-ld=lld -Wl,--hash-style=sysv \
  -Wl,-e,fixture_entry -Wl,-z,now -o /tmp/armr-format-owned.so \
  crates/armr-bionic/tests/reference/format_guest.c
cargo run -p armr-bionic --release --features native-jit-fixture \
  --example format_guest -- /tmp/armr-format-owned.so
```

The no-stack-protector option is only for this owned standalone fixture;
stack-guard migration is separate. No binary or proprietary input is
included.

Follow-up verification: optimized all-feature Bionic 73/73 actual Linux
tests, including the genuine nested worker route and destination-receipt
control; separate compiler-produced DSO example PASS. Linux default and
all-feature strict Clippy and Windows MSVC all-feature cross lint PASS.
Native Windows execution is not claimed by these checks.

C14 combined secure global guard: original A2 compiler-protection slice
merged with typed dispatch. Read-only OS-random global guard shares the
session TP canary and exact map owner. Compiler-detected corruption is
terminal (both native processors stopped), not a normal guest return.
Actual strong-protector fixture returns 833 on healthy path and refuses
the guarded write and mismatch controls; no disabled protection.

Additional frame hardening: all genuine worker/primary and nested guest
frame routes now validate exact live attached TP MappingKey and guarded
stack/SP before any imported operation, including scalar leaf imports.
The low-level scalar entry for controlled fixtures remains separate.
Actual owned ARM64 worker controls switch SP to a nonstack writable map
or TPIDR_EL0 to non-TLS data and then attempt gettid; both refuse
InvalidStart, preserve join output canary, and reclaim worker resources.
Combined optimized Linux Bionic 76/76 and strong-protector fixture pass;
Linux and MSVC cross strict Clippy pass. Native Windows execution remains
a separate integration/CI result.
