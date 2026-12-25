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
| bionic_files | fd.rs, grants.rs, stat.rs, platform/contained, metadata, positioned, locks; native regular-file create/read/write/seek/stat/dup/locks, traversal and link refusal, random device | directory iteration and create/remove/rename/link, aliases/read_chk, pipes, virtual proc/sys data, append, file-backed MAP_SHARED, statfs/statvfs, modes/timestamps, original lock rollback/Windows runtime parity |
| bionic_format | open | typed register and AAPCS64 varargs, locale-aware printf/scanf, destination allocation; no host arbitrary format varargs |
| bionic_jumps | open | full saved AArch64 registers, SP, FP and staged native execution non-local return; validate restoration against original assembly fixtures |
| bionic_locales | strings.rs ASCII C-locale strcasecmp subset | locale objects, conversion and classification, C locale tables, wide/UTF multibyte, per-thread locale |
| bionic_log | open | Android/systems logging through bounded/redacted diagnostics, typed formatting |
| bionic_math | open | result vector regs and IEEE special cases, rounding, FPCR, exception semantics |
| bionic_numbers | open | C-locale parsing with endptr/errno/range, FP returns and div aggregate ABI |
| bionic_process | environment.rs, lib.rs, memory.rs; real process-local env, pid, auxv/page query, syscall 98 private futex | putenv pointer alias/environ, explicit exit/abort lifecycle, other syscall implementations, accurate resource/CPU/prctl/thread identities, no fabricated security values |
| bionic_properties | open | report only explicitly supported runtime capabilities; previous SDK/model properties not sufficient evidence; no device certification spoofing |
| bionic_random | random.rs; OS entropy descriptor + deterministic integer rand streams | drand48 FP result and actual baseline full PRNG differential; corrected signed mrand48 result noted |
| bionic_runtime | partial shared Services; real ELF→Dynarmic→named imports, shared Broker | full all-module registration, runtime lifecycle/teardown/quiescence, packaging; lead coordination |
| bionic_signals | open | checked guest signal ABI and dispatch/signal masks, never deliver arbitrary host signals |
| bionic_stdio | open | guest FILE representation and buffered I/O/format/scan/offset semantics, per-thread stdio safety |
| bionic_sync | sync.rs/futex.rs; real mutex/condition/semaphore host threads, actual native AArch64 two-worker futex wait/wake and TLS/errno cancellation | rwlocks, broader attributes and foreign/inline mutex ABI, guest scheduler and original thread fixture parity, monotonic deadline correction under arbitrary wall-clock changes |
| bionic_thread_state | tls.rs/memory.rs; pinned errno slot+stack guard, logical IDs, lease and allocation identity, scheduler yield | native thread naming/priority/affinity, Java detach integrated before storage release |
| bionic_threads | actual shared CPU worker fixture only | user guest pthread_create/join/detach/attrs/scheduling, guest callback ordering/once/sort, session-owned registry of workers; requires integrated scheduler |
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
