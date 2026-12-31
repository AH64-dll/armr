# DN: bounded ELF mapping lookups on the Android ARM64 CPU path

## What changed

Each ARM64 execution session keeps at most one validated window into a committed ELF mapping. For a matching range it can go directly to that image rather than finding the graph, image and segment again for every guest memory access. A window never caches mutable bytes or a raw pointer; reads and writes still lock the actual image and perform checked slice copies. Read/write permissions, RELRO boundaries and whole-access checks remain in force. A pending or rolled-back image cannot produce a reusable window. A graph reset invalidates the old view. Existing checked handling remains available for all other ranges. There is no per-package exception.

The optimization was selected from the application, not from a synthetic bandwidth test: one diagnostic run of the unmodified Android Waving Cubes render thread made over 133 million checked module reads and over 6 million writes while direct heap access was already enabled. Most sampled non-heap reads targeted mutable ELF segments, not read-only constants. Diagnostic counters are not in the timed release.

## Repeatable measured scope

Same distributor-independent raylib Waving Cubes Android APK, same Rust CLI, same host and software EGL in all cases. The CLI imports the unmodified game, launches it, and waits for the Android worker to render the real 3D workload, close normally and return the app to Ready. CPU tracing off. Each series includes an uncounted warm-up pair; old/new order reverses. Frame totals are whole frames in a fixed runtime window, not a GPU or commercial-game FPS benchmark. Counts include startup and shutdown fluctuations. Use the unmodified example compare_hosts.py to replay against the previous DM and DN packages.

| Linux window | Before, frames (pairs 1–4) | After, frames | Medians (before → after) |
|---|---|---|---|
| 10s | 29, 31, 29, 31 | 35, 36, 34, 35 | 30 → 35 |
| 14s | 36, 40, 43, 44 | 49, 46, 46, 36 | 41.5 → 46 |

Both series and binary hashes are in [10-second evidence](measurements/waving-cubes-DN-10s.json) and [14-second evidence](measurements/waving-cubes-DN-14s.json). The previous engine and new one independently passed all 437 native checks on Linux and rendered byte-identical 1280×720 frame-120 captures. The mixed APK passed 443 checks; the real OpenJDK JNI probe and 168 Rust runtime tests passed. The Windows native release is cross-built, not executed on a Windows machine. No extrapolation to hardware GPU timing, commercial games, services or other workloads.
