# ARMR Rust migration — living progress ledger

**Baseline:** `04f69c42d58ae35ebb3c7e4ce8acbda1dca6e7b5`  
**Integration:** `rust-migration` (separate from main; fast-forward checkpoint pushes only)  
**Plan:** [RUST-MIGRATION-PLAN.md](RUST-MIGRATION-PLAN.md)

## Checkpoint C1 — Rust component foundation (2026-12-25 UTC)

Status **IN_PROGRESS**, component tests only. Source integration SHA `556dfdf3b51b4da6dc2a777f0883f5669b6dba74`; lockfile commit `bba3563`. All six lanes have reviewed local worktrees. Original Windows C++ runtime files untouched.

| Task | Changes | Lead integration SHA(s) | Reviewer/evidence | State |
|---|---|---|---|---|
| A0 | Exact 158-baseline-file inventory, lawful synthetic ELF fixtures, CI manual workflow and native Windows baseline recipe | 4326630, 1b04a28, 556dfdf | QA independently generated baseline bytes and verified ELF differential; Windows baseline/runtime still not run | IN_PROGRESS |
| A1 | Rust 1.85.1 workspace, value/errors, checked guest ranges, safe ZIP/profile inspector and explicit diagnostic CLI, session lifecycle/cancel, versioned borrowed Dynarmic C ABI | 0a282e3, f038b3e, bba3563 | QA reviewed archive metadata, cancellation, escaped output; Linux strict Clippy/fmt and fixtures; C11/C++20 adapter objects compiled, no linked JIT call | IN_PROGRESS |
| A2 | Checked ELF and mapped guest memory, bounded dynamic linking/relocations, permissions, typed AArch64 call marshalling | 8ef057b, d8ed804, 432b58b, c5bae51 | Independent fixture differential: 24/24 preload maps, 307,200 bytes; 50/50 link/refusal outcomes (37 linked/13 refused), 475,136 relocated bytes, dependencies/exports/init sequence matched. No actual guest code run in C1. | IN_PROGRESS |
| A3 | Platform clock/Stop gates, FD and TLS service dispatch, private futex, mapped-memory preflight and stale-map writeback handling | 0d753f0, f416c7b, cf1c7f4, 810e4e8, d0d1d9e | Linux native clocks and controlled Rust guest-memory/FD/futex fixture tests; independent peer review; guest backend not wired | IN_PROGRESS |
| A4 | JNI descriptor/UTF/argument decoding and per-thread reference state | 7f85ecb | Independently release-built from exact lane commit: 11/11 fixtures; no guest JNI dispatch/JVM run | IN_PROGRESS |
| A5 | Bounded timed-discard audio contract, pointer/key queues, C/Rust EGL/GLES readback and swap adapter | 39c1c74, 94dab79, 165f60d, 2c929de | Independent real Mesa llvmpipe EGL pbuffer pixels, row order and stale/invalid context checks; physical video/audio and Window runtime not run; silent audio only | IN_PROGRESS |
| A6 | Full Rust application launch and both native platforms | — | NOT VERIFIED: no end-to-end Android execution, Windows native baseline/graphics, or physical Linux window/audio | BLOCKED ON INTEGRATION |
| B1–B7 | Feature expansion | — | No Stage B gate entered. | NOT STARTED |

**Integrated test result:** `cargo +1.85.1 fmt --all -- --check`, `cargo +1.85.1 test --offline --workspace --all-targets` (59 unit/integration cases across current 12 crates), `cargo +1.85.1 clippy --workspace --all-targets --offline -- -D warnings` succeeded on Linux x86-64. Diagnostic CLI `doctor` and `list-profiles games` ran on Linux; doctor explicitly reports no guest execution. Exact locked clean-release independent rerun requested. Native Windows CI recipe checked in; it is manual-only, no remote workflow was launched. No real APK, game assets, account credentials, external services or Google SDKs used. This checkpoint is not a build that can play games.

**Next:** integrate remaining independently reviewed lane changes; construct ARM64 synthetic JIT invocation from Rust-owned memory, module graph and imported services; run independent source/fixture comparisons. Add actual JNI guest table, app lifecycle/session/worker bridge and graphics contexts. Native Windows acceptance requires a suitable Windows environment/runtime.

## Checkpoint C2 — real bounded native guest execution (2026-12-25 UTC)

**Status:** A6 remains HOLD. Reviewed implementation frozen at `692502055017515a68c9be0ad7acf5ef7e2e0f60`; additional QA evidence-only commit `558c8b507516dfe262500b6b91797db772fb3a0e`. C1 remote checkpoint `c0c680641a5c24a2f911cd06f35f74339325a789` had identical source tree to local `bf74591`. No main changes.

* **A1/A2:** Real pinned Dynarmic source (`9d4582339990d4eae53f1dc7160686920fc2075c`) compiled on Linux; exact independently compiled C ABI wrapper library SHA256 `a7f5731026f97bc4448cc4ac5b06ea71cb3ef13337cf0169715dd352e9c0d29f`. Guest CPU uses Rust-owned checked maps, distinct execute/read/write permissions, finite translated-tick slices, typed register/stack arguments, return/SVC gates, cancellation and fault poisoning. Actual self-authored ELF ran eight arithmetic/store/reload cases; opt-in root CLI returned exact x0 and Stopped; unknown exports and absent trust flag rejected. Guarded stack, heap, module catalogue and ELF relocation controls passed.
* **A3:** Executed original ARM64 ELF with dynamic GOT import relocations into Rust bionic gettid, clock_gettime, owned-FD read, invalid-FD error and errno storage. Verified guest memory and return. Real Linux clock/file/futex behavior and 24/24 original C++ atexit trace comparisons passed. Current host API scope is partial; no full Android system services.
* **A4:** Actual guest JNIEnv table and trampolines ran slots 167/164/168/23 (NewStringUTF, lengths, DeleteLocalRef), UTF-16=4 / modified UTF-8=9 and zero remaining refs. Real exported guest JNI_OnLoad called JavaVM::GetEnv then JNIEnv::GetVersion, returned JNI 1.6 attached and -2 detached with restored SP. Separate desktop Java Probe oracle passed; this is not hosted ART or full Rust/JVM embedding. Lifecycle state and callback handling still must connect to actual APK runtime.
* **A5:** Real guest ARM64 ELF selected red/green lower and blue upper pixels through Rust GLES imported calls and actual Mesa llvmpipe EGL pbuffer swaps; invalid guest surface rejected without swap. Offscreen software GPU fixture only; legacy Windows fallback preserved; Windows visible window, Linux X11/Wayland visible session and physical graphics/audio not verified. Disposable Xvfb session could not open a local socket in cloud; no permission weakening attempted. Silent timed OpenSL worker now runs off UI thread; audible output still Stage B.
* **A0/QA:** 158 pinned baseline blobs inventoried; 24/24 pre-relocation load maps and 50/50 dynamic-link fixture outcomes (37 linked / 13 refused, 475,136 compared post-link bytes) remain matched. Original NativeActivity source fixtures and SDK/NDK build instructions exist; **neither APK built nor launched**. Build artifacts/game packages not committed.

**Independent exact results:** 90/90 default Linux Rust workspace checks, 98/98 opt-in native-feature checks (inclusive), 13/13 default CLI controls and 10/10 real opt-in main CLI cases (8 actual guest results, 2 explicit refusals). Clean archive rebuild and independent exact wrapper recompile; recorded hashes. fmt and Clippy -D warnings passed. Windows MSVC target **type-check only** passed with cross target std; no Windows native linker/runtime or actual game playback. The default C++ entrypoint is untouched.

**Next:** continue A2 multi-core/guest-memory correctness; A3 contained OS/libc services; A4 NativeActivity callback ABI, runtime linking and lawful package staging; A5 guest EGL activity lifecycle; A6 real fixture APK and visible window/audio-device acceptance, Windows user/CI test. Stage B speed/audio/Google frameworks and game compatibility not started because A6 is not met. All six active at checkpoint; no protected packages, real accounts, device integrity bypass or unsupported service impersonation.

## Checkpoint protocol
Only lead advances remote rust-migration, with no force push. Record UTC, task ID, lane, exact parent/base/change SHA, coverage delta, actual checks/platform, reviewer and blockers; preserve last verified SHA. A commit cannot contain its own hash: its file history identifies the ledger checkpoint. See full plan for criteria and resume workflow.

