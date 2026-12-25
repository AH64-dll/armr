# ARMR Rust migration — living progress ledger

**Baseline:** `04f69c42d58ae35ebb3c7e4ce8acbda1dca6e7b5`  
**Integration:** `rust-migration` (separate from main; fast-forward checkpoint pushes only)
**Plan:** [RUST-MIGRATION-PLAN.md](RUST-MIGRATION-PLAN.md)

## Current state
- P0 — plan authored; INITIAL DOCS ONLY. No source edits, dependency installs, compile, runtime tests, APKs, or release attempted.
- A0–A6 — NOT STARTED. Current Windows C++ baseline is the reference, not a newly validated build.
- B1–B7 — NOT STARTED. Stage B waits for independent Stage A parity gate.
- Last known implementation SHA: baseline above. Main unchanged.
- Actual fixture coverage must be derived from the pinned Git tree at A0.
- Native Windows/MSVC and actual Windows/Linux display/audio runtime evidence are outstanding.
- Next: after implementation authorization, assign six lanes, establish baseline inventory and test matrix.

## Checkpoint record template
| UTC | Task | Lane | Parent SHA | Change SHA | Files/coverage delta | Actual checks + platform | Reviewer | Status | Blocker/next action |
|---|---|---|---|---|---|---|---|---|---|
| 2026-12-25 | P0 | Lead | 04f69c42 | This document's containing commit | Plan and ledger only | Source/reference inspection only; no builds/tests | Pending implementation review | PLAN_ONLY | Begin A0 after authorization |

Record exact commit SHAs in later entries; the first plan-only commit can be identified via file history (a commit cannot embed its own SHA). Include links to sanitized evidence and last green SHA. Never include credentials, private user data, extracted game files, copyrighted third-party assets or unauthorized service payloads.

## Lane table (pending)
| Lane | Owner | Task | Last change | Reviewer | State |
|---|---|---|---|---|---|
| 1 | Lead/session | A0 then A1 | — | 6 | Awaiting authorization |
| 2 | CPU/ELF/memory | A1 then A2 | — | 3 | Awaiting authorization |
| 3 | Host/bionic | A3 | — | 2 | Awaiting authorization |
| 4 | Graphics/audio/input | A5 | — | 6 | Awaiting authorization |
| 5 | JNI/framework/services | A4 | — | 3 | Awaiting authorization |
| 6 | QA/release/security | A0 test matrix | — | 1 | Awaiting authorization |
