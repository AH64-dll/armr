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
| bionic_files | fd.rs, grants.rs, stat.rs, platform/contained, metadata, positioned, locks; native regular-file create/read/write/seek/stat/dup/locks, traversal and link refusal, random device | directory iteration and create/remove/rename/link, aliases/read_chk, pipes, virtual proc/sys data, append, file-backed MAP_SHARED, statfs/statvfs, modes/timestamps, original lock rollback/Windows runtime parity |
| bionic_format | open | typed register and AAPCS64 varargs, locale-aware printf/scanf, destination allocation; no host arbitrary format varargs |
| bionic_jumps | open | full saved AArch64 registers, SP, FP and staged native execution non-local return; validate restoration against original assembly fixtures |
| bionic_locales | strings.rs ASCII C-locale strcasecmp subset | locale objects, conversion and classification, C locale tables, wide/UTF multibyte, per-thread locale |
| bionic_log | open | Android/systems logging through bounded/redacted diagnostics, typed formatting |
| bionic_mappings | mappings.rs, core bounded guest pages; anonymous/private-granted snapshot tests | original MAP_SHARED snapshot/writeback, stack flags, raw syscall routing, beyond-EOF SIGBUS, native Windows |
| bionic_math | open | result vector regs and IEEE special cases, rounding, FPCR, exception semantics |
| bionic_memory | core checked GuestHeap + alloc.rs; actual bounded heap fixture | legacy allocation/address policy, runtime parity and Windows |
| bionic_memory_ops | memops.rs, strings.rs; checked byte copies/set/compare/search | remaining libc/fortify paths, wider coverage and performance equivalence |
| bionic_numbers | partial numbers.rs | C-locale parsing with endptr/errno/range, FP returns and div aggregate ABI |
| bionic_process | environment.rs, lib.rs, memory.rs; real process-local env, pid, auxv/page query, syscall 98 private futex | putenv pointer alias/environ, explicit exit/abort lifecycle, other syscall implementations, accurate resource/CPU/prctl/thread identities, no fabricated security values |
| bionic_properties | properties.rs; checked __system_property_get for actual ARM64 guest ABI and ARMR product identity | Android API/release, security flags and integrity/device certification not established; no fabricated values and no GMS privilege or certification claims |
| bionic_random | random.rs; OS entropy descriptor + deterministic integer rand streams | drand48 FP result and actual baseline full PRNG differential; corrected signed mrand48 result noted |
| bionic_runtime | partial shared Services; real ELF→Dynarmic→named imports, shared Broker | full all-module registration, runtime lifecycle/teardown/quiescence, packaging; lead coordination |
| bionic_signals | open | checked guest signal ABI and dispatch/signal masks, never deliver arbitrary host signals |
| bionic_stdio | partial stdio.rs | guest FILE representation and buffered I/O/format/scan/offset semantics, per-thread stdio safety |
| bionic_sync | sync.rs/futex.rs; real mutex/condition/semaphore host threads, actual native AArch64 two-worker futex wait/wake and TLS/errno cancellation | rwlocks, broader attributes and foreign/inline mutex ABI, guest scheduler and original thread fixture parity, monotonic deadline correction under arbitrary wall-clock changes |
| bionic_thread_state | tls.rs/memory.rs; pinned errno slot+stack guard, logical IDs, lease and allocation identity, scheduler yield | native thread naming/priority/affinity, Java detach integrated before storage release |
| bionic_threads | actual guest pthread scheduler and shared CPU fixture; partial workers.rs | user guest pthread_create/join/detach/attrs/scheduling, guest callback ordering/once/sort, session-owned registry of workers; requires integrated scheduler |
| bionic_time | platform linux_clock/windows_clock + lib.rs; real OS clock domains, CPU clocks, timespec/timeval, nanosleep/usleep, cancel | calendar/timezone/gmtime/localtime/strftime/strptime, difftime FP return, Windows high-resolution waitable backend and telemetry, exact invalid-input/clock parity |
| bionic_tls | tls.rs; key allocation/deletion/reuse, per-thread values, deterministic guest-destructor passes, attach/detach validation | runtime must drive guest destructor callbacks with bounded iterations before thread detach; original thread callbacks/Windows evidence pending |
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
