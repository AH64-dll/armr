# Bounded synthetic subprocess latency controls (not game benchmarking)

These are two independent warm, fresh-process runs of exactly the same original headless canaries, against C4 and C5 release executables built from separate clean checked-out source trees with matching features. Both raw JSON receipts include the distinct binary digests, declared source revisions, same archived native Dynarmic bridge digest, same original fixtures and host kernel/architecture. The measurement utility copies and rehashes the executables and wrapper; its earlier attempt using identical binaries from a shared target directory was invalid and is excluded entirely from these receipts.

Ten recorded samples per scenario/implementation, alternating reference/candidate order after warm-ups. The agent workloads were running concurrently on the shared Linux cloud; there was no exclusive CPU scheduling, hardware display/GPU/audio, controlled thermal/power state or original C++ game baseline. This is wall time through subprocess completion, not time to first physical frame, user-perceived responsiveness, or FPS. At n=10, the reported empirical p95 using nearest rank equals the maximum.

| Scenario | Lead C4 → C5 median, ms | Independent C4 → C5 median, ms |
|---|---:|---:|
| Bare owned arithmetic | 114.026 → 110.358 | 118.598 → 115.448 |
| Direct CPU lifecycle | 150.300 → 171.689 | 104.659 → 104.760 |
| Supervised CPU lifecycle | 117.437 → 136.857 | 110.955 → 106.584 |

The direct lifecycle median in the independent repeat is effectively unchanged; lead timings differ materially. Tails also change direction between scenarios and repeats. These measurements demonstrate the executable measurement protocol and its sensitivity to contention, **not a reliable speedup or regression result**. The required Stage A matched performance gate is **not met**; a later authorized dedicated physical test on comparable hardware must preserve exact inputs, feature build, environment and baseline. Do not start general performance optimization or Stage B merely because these samples exist.

- [Lead raw receipt](c4-c5-lead-warm.json)
- [Independent QA raw receipt](c4-c5-independent-warm.json)
