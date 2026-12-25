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

## Checkpoint protocol
Only lead advances remote rust-migration, with no force push. Record UTC, task ID, lane, exact parent/base/change SHA, coverage delta, actual checks/platform, reviewer and blockers; preserve last verified SHA. A commit cannot contain its own hash: its file history identifies the ledger checkpoint. See full plan for criteria and resume workflow.

