# AR: guest memory protection on fragmented maps

ARMR now revisits only changed Rust mapping intervals and the adjacent boundary pair after mprotect/msync. The previous logic allocated a temporary key for every mapping and revisited unrelated intervals. Fixed remaps remove only overlapping records; validation, backing offsets, guest protection delegation and failure diagnostics are preserved. Successful calls are quiet by default; set ARMR_TRACE_MAPPINGS=1 before startup to print them.

## Real local app comparison

The same self-authored ARM64 APK ran on the packaged AQ Linux host and the new native host, with software Mesa. The opt-in guest used 257 mapped 4 KiB pages, alternating protection, then 768 pairs of page changes. It checked the page bytes, returned the whole mapping to read/write, and unmapped it. The table is guest wall-clock time for that measured 1,536-call section only; it is not FPS, app launch time or a commercial workload. Seven alternating-order paired launches; the separate equal-verbosity check used five additional candidate launches.

| Local host and logging | Samples (µs) | Median (µs) |
|---|---|---:|
| AQ (old, success tracing always on) | 18560, 22482, 15878, 19067, 22410, 24185, 41867 | 22410 |
| AR default | 1722, 7100, 2312, 3196, 5855, 2539, 2342 | 2539 |
| AR with the same success tracing enabled | 12460, 191825, 5944, 7591, 6749 | 7591 |

AQ logged 1,670 successful mapping operations in the measured app run including setup; AR default logged zero and the opt-in restored all 1,670. A user can repeat the diagnostic after importing the included game: create an empty file tests/game/build/data/armr-profile-mappings in the extracted package and run ./Run-Demo.sh --headless. Remove that optional marker to resume ordinary launches. No marker is distributed.

Linux native release built, the Rust mapping unit checks and strict runtime Clippy passed, and the Windows Rust target type-checked. The conventional native and mixed declaration fixtures remain regression gates. No real Windows, hardware GPU or commercial-game speed claim. The Rust migration and Google Play service integrations remain incomplete.
