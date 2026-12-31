# DM: Java Activity decisions and real event handling
The bounded Rust execution path supports DEX 31t packed and sparse switches as specified by Android's [bytecode reference](https://source.android.com/docs/core/runtime/dalvik-bytecode). Tables are aligned, bounded data; branch and case targets are validated against real instruction boundaries, not payloads or instruction interiors. Sparse keys must increase, dense endpoints must fit signed 32-bit values, and the app cannot fall through and execute table bytes. Private, nonstatic methods declared by the selected Activity can call each other on that actual Activity receiver. Existing depth, instruction, access and arity rules remain; we do not pretend to support arbitrary virtual methods or all Android services.

## Try the Android app
The original Station Dial Java Activity passes through javac and Android D8; the host has no special handling for the package, station or colors. Linux:
1. `./Try-Managed-APK.sh prepare ./examples/station_dial/station-dial.apk ./DialLibrary`
2. `./Try-Managed-APK.sh run --trusted-owned-apk ./DialLibrary --int-extra frequency 27 --interact`
3. Tap anywhere: the green indicator changes to violet, cyan, charcoal, then the Android Activity calls finish. Start instead with -2000, -41, 27, 459, 30000, or an unrecognized integer for six different entry states. This is an authored compatibility example, not a commercial game.

Windows: in the extracted package run `.\\Try-Managed-APK.ps1 -Apk .\\examples\\station_dial\\station-dial.apk -NewLibrary .\\DialLibrary`, then `$env:ARMR_HOME=(Resolve-Path .\\DialLibrary).Path` and `.\\bin\\armr.exe run app --wait --trusted-owned-apk --int-extra frequency 27 --interact`. Cross-built; not run on an actual Windows desktop.

## Evidence and limits
DL declined this same APK during ordinary prepare. DM prepared five method bodies and ran all six signed-input/default selections. Independent BMP decoding verified the app's expected color at all 230,400 pixels per frame; four SDL input events went through the real viewer and Java callback, resulting in four confirmed window states and Android finish/destroy. No physical mouse, GPU, or Google provider was used. Local independent APK regression: publisher-provided SmallestAPK still displays its Egyptian Arabic text.

## Performance observation, not a new optimization
Four alternating paired eight-second launches of the unchanged DL host running the unmodified raylib Waving Cubes Android scene, same Linux machine/software EGL and 3,375-cube workload. With the already-default eligible direct-memory path: 20, 19, 22, 23 frames; with explicitly checked memory: 14, 16, 16, 14. Every launch shut down normally. These are workload counts (medians 21 and 15), not commercial-game or Windows FPS. Separate profiling is diagnostic and is off by default. This observation is not caused by the DM Java changes.
