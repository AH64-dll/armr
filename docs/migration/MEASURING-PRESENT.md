# Measuring host presentation timing

Run the same imported, authorized game/profile through `armr run <id> --wait` before and after a change, with the same host display, driver, resolution, presentation mode, pacing switches and input. Save stdout; do not include personal account or game data in reports. Discard warm-up and compare multiple matched runs. A string of `ISOMR_PRESENT_COST` records is not by itself a speedup.

Every 120 successful host presents, the line reports the number and distribution of elapsed intervals in milliseconds. The first window has 119 measured intervals; later windows have 120 and include the interval across the previous boundary. `p50_ms` is the median; `p95_ms`, `p99_ms` and `max_ms` expose long frames hidden by the average. Samples use nearest rank. `gdi_ms_per_frame` measures the Windows CPU readback/blit path averaged over the whole window; it is zero on the direct path. These are host timestamps (including the application's waits), not GPU timer queries, scanout timing or commercial-game FPS. Compare distributions on the target machine before drawing performance conclusions.

The owned synthetic guest exercises two consecutive windows as part of the Linux and Windows acceptance workflow. Passing validates reporting and framing, not the performance of another app or a physical GPU.
