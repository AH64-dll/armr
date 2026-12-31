# Measuring host presentation timing

Run the same imported, authorized game/profile through `armr run <id> --wait` before and after a change, with the same host display, driver, resolution, presentation mode, pacing switches and input. Save stdout; do not include personal account or game data in reports. Discard warm-up and compare multiple matched runs. A string of `ISOMR_PRESENT_COST` records is not by itself a speedup.

Every 120 successful host presents, the line reports the number and distribution of elapsed intervals in milliseconds. The first window has 119 measured intervals; later windows have 120 and include the interval across the previous boundary. `p50_ms` is the median; `p95_ms`, `p99_ms` and `max_ms` expose long frames hidden by the average. Samples use nearest rank. `gdi_ms_per_frame` measures the Windows CPU readback/blit path averaged over the whole window; it is zero on the direct path. These are host timestamps (including the application's waits), not GPU timer queries, scanout timing or commercial-game FPS. Compare distributions on the target machine before drawing performance conclusions.

The owned synthetic guest exercises two consecutive windows as part of the Linux and Windows acceptance workflow. Passing validates reporting and framing, not the performance of another app or a physical GPU.

## Which guest-memory path is actually configured?

Set `ARMR_REPORT_MEMORY_PATH=1` when launching the same trusted fixture, for example `ARMR_REPORT_MEMORY_PATH=1 armr run testgame --wait` in a POSIX shell or `$env:ARMR_REPORT_MEMORY_PATH='1'` in PowerShell. Every successfully initialized CPU session emits a short receipt with its configured mode and address-width bits, not guest addresses or content. `direct-eligible` means the bounded table is actually installed; individual unmapped/restricted pages still use checked callbacks. `checked-observed`, `checked-requested` and `checked-unavailable` are respectively the ordinary observation path, an explicit `ARMR_NO_DIRECT_TABLE=1`, and a table the current arena cannot provide.

The owned game gate exercises normal startup and a separate normally terminating checked-only process. The membership and number of sessions can vary by game. No per-access instrumentation is enabled by the receipt. To measure an effect, compare *identical* game, input, backend, pacing, and machine across repeated runs with and without the explicit override. A selected table is not a hit-rate measurement and does not prove a game-level speedup.

### Matched measurement with an unchanged Android game

From the editable source, run `python3 examples/raylib_snake/compare_memory.py /path/to/extracted-ARMR --out new-report --linux-offscreen` on Linux
(or omit the offscreen switch for a separately reported desktop measurement).
This creates its own game library, verifies the stock Android payload, records
both actual CPU sessions' paths, and requires clean game shutdown. It runs
one warm-up per mode followed by four alternated pairs; it does not mix
windows from different runs into a single timing sample.

In the [ten-launch Linux software run](measurements/raylib-snake-linux-software-memory.json)
with the BZ binaries, the two modes used the same raylib Snake game, no input
and six seconds per trial. Measured direct-mode first-window p95 was lower in
four of four pairs (median 23.30 vs 32.86 ms), but the median frame count in
six seconds did not improve (319 vs 327; direct trials 291–335, checked
305–332). No overall FPS increase, hardware result or commercial-game claim.
The guest is paced and the shared software-rendering host is noisy.
