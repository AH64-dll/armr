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
