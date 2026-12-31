# DH: real Android memory-backed level data and saves

A new first-party Rust implementation of Android libc's `fmemopen` lets an app treat its own fixed-size guest buffer as a FILE. It accepts r, w, and a, including update (+) and binary modes. Streams can seek, preserve embedded zero bytes, append after seeking without overwriting the prefix, and return short writes when they run out of capacity. New private buffers are retained only until close. They never expose a host descriptor, create a host file, or contact a service. This is not `open_memstream` or full libc. A single stream is limited to 64 MiB. This API stores a memory record; an app must separately persist it to disk when persistence is needed.

## Run it

    ./Try-Local-APK.sh prepare examples/memory_level/Warm.apk './Warm game' worker
    ./Try-Local-APK.sh run --trusted-local-app './Warm game' --headless

Run the same pair with `Cool.apk` and another directory. The APKs have the same first-party drawing and input code, with a different level byte. The guest genuinely opens the level with `fmemopen`, reads its text header and binary record, checks EOF, seeks, rejects an invalid seek, updates and appends to a separate memory record, and draws its palette using Android's NativeActivity API. Remove `--headless` to try the window on a Linux desktop. The Windows native executable is supplied for owner testing. The included `Probe.apk` exercises short reads through a guest-defined callback rather than a fixed memory stream. Sources: `examples/pulse_tiles/memory_level.hpp` and `cookie_probe.hpp`.

## Verified boundaries

- On DG this same kind of app reached its native entry point but could not proceed past an unresolved `fmemopen` call. On the new host the Linux Android app completed its checks and presented both 1280×720 color layouts. The warm level showed red/green/blue/yellow in the four corners; the cool record reversed that order. These are real offscreen guest frames, not reconstructed images. Android source references used as behavior references: [bionic memory-stream implementation](https://android.googlesource.com/platform/bionic/+/master/libc/stdio/fmemopen.cpp) and [stdio tests](https://android.googlesource.com/platform/bionic/+/master/tests/stdio_test.cpp).
- A separate app issued one 4 KiB bulk read with 128 short ARM64 callbacks, validating every output byte and checksum. Direct callback writes to the final destination rose from 1/128 to 128/128. The old/new comparison split the six timed pairs 3–3 (medians 3.675 vs 3.795 ms); **no speedup or FPS improvement is established**. A separate proposed callback-executor cache did not produce a reliable gain and is not included.
- The stock Android raylib gamepad sample's composited Linux frame remained byte-identical across the bulk-read change. The sorted import registry was restored. Linux tests here used SDL/Mesa offscreen and existing virtual audio where applicable. No commercial, physical output, Windows execution, or online Google Play result is claimed.
