# CC: real 3D rendering and bounded Rust buffer uploads

## What actually ran

The unmodified [raylib Waving Cubes example](https://github.com/raysan5/raylib/blob/c1ab645ca298a2801097931d1079b10ff7eb9df8/examples/models/models_waving_cubes.c), built as an actual ARM64 Android NativeActivity, drew 3,375 animated cubes per frame. ARMR's ordinary import/run path translated it, presented the guest's 800×450 render onto a real 1280×720 software/offscreen framebuffer, and completed Android destroy, worker exit and return to Ready. The upstream raylib Snake game is still a separate interactive regression.

[Actual composited Linux frame](measurements/waving-cubes-linux.png) · [paired receipts](measurements/waving-cubes-staging.json)

## What changed

The Rust GLES bridge previously reserved a fresh temporary allocation for every nonempty upload on glBufferData, glBufferSubData or buffer storage. The bridge still validates guest address ranges, binding, mapped state and capacities. It still passes the driver only a host-owned pointer after the bounded read succeeds. It now reuses a share-group-owned staging vector for uploads up to 256 KiB, under the existing exclusive lock. Larger uploads use a temporary vector that drops after the synchronous call. Retirement frees the retained staging. Null inputs/orphans still allocate nothing. This is not a direct or unchecked guest-memory pointer.

`ARMR_REPORT_UPLOAD_COST=1` emits aggregate counts, not memory contents. In one separate actual playthrough, **1354 small uploads required 1 capacity growth request, retained 98304 bytes and used no oversized staging**. The old path called try_reserve_exact on an empty vector per nonempty upload. With `ARMR_REPORT_IMPORT_COST=1`, a guest thread's busiest native imports can be inspected without dumping guest registers or pointers. GL draw, event wait, swap and buffer data all accounted for time; a frequent math import was not automatically the largest measured wall-time contributor.

## Speed claim, deliberately narrow

Same unchanged APK, same software backend, timeout of eight seconds; one warm-up per host followed by four counterbalanced pairs. Median frame counts were 24.0 on CB and 25.0 on CC. Each side won two pairs. Fewer requested allocations is real; these runs do **not** establish a consistent frame-rate gain. Total process time includes startup and shutdown. At this scene complexity the software-rendered result is still slow. Repeat with `examples/waving_cubes/compare_hosts.py --baseline OLD_PACKAGE --candidate NEW_PACKAGE --out NEW_RESULTS` on a quiet machine. The synthetic profiler and traced run were not enabled in the paired measurement.

## Boundaries

Linux validation used offscreen Mesa software rendering, not a physical GPU. Windows has a locally cross-built x64 native host and the same pinned APK; Windows execution, actual speakers, handset games, real Google services, general Android compliance and a full pure-Rust runtime remain unverified/incomplete. There are no GitHub writes or CI dependencies.
