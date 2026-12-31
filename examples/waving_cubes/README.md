# raylib Waving Cubes, unmodified Android 3D workload

The original [Waving Cubes example](https://github.com/raysan5/raylib/blob/c1ab645ca298a2801097931d1079b10ff7eb9df8/examples/models/models_waving_cubes.c) is by Codecat and Ramon Santamaria, 2019–2024, under the zlib/libpng license. Source and raylib are pinned in `sources.json`. This is a real upstream 3D example, not a commercial game or a conformance suite. Its camera animates while 15 × 15 × 15 cubes are drawn each frame; ARMR does not replace, time-freeze or reduce that workload. There is no copyrighted soundtrack, online service or real-account login.

## Run the packaged Android guest

From the Linux package, run `./Run-Waving-Cubes.sh` on a desktop, or add `--headless` for an eight-second local software-EGL run with an actual composited BMP in `demo-output/waving-cubes.bmp`. The Windows development archive has `Run-Waving-Cubes.cmd --quick`; first follow its native dependency instructions. The Windows PE is cross-built; a real Windows run is still required.

## Rebuild the unsigned test APK (no network access during build)

Supply the specified upstream revision in `$SRC/raylib`. Run `python3 build.py --source "$SRC" --ndk "$ANDROID_NDK_HOME" --aapt2 "$AAPT2" --android-jar "$ANDROID_JAR" --out /tmp/wavingcubes.apk`. Source digests are checked first. The original example and engine are compiled unchanged against NDK NativeActivity glue; no Java Activity, Android system image or compiled game assets are bundled.

## Optional profiling

`ARMR_REPORT_IMPORT_COST=1` reports the six costliest native imports in a sufficiently busy call. Counters include waiting, GPU-driver work and import handling, not all guest/JIT time. `ARMR_REPORT_UPLOAD_COST=1` counts small Rust-staged transfers, staging-capacity growth, larger one-shot transfers and final retained bytes at share-group retirement. Neither option needs to be on during ordinary play. A count or Linux llvmpipe result is not a commercial-game/hardware FPS result.
