# DO: independently controlled Java AudioTrack channels

This fixes an audible compatibility issue on the native ARM64 Android runtime. The old implementation rounded scalar volume into millibels, rejected out-of-range numbers instead of clamping and did not implement separate left/right gains. A Java AudioTrack streaming PCM, including a track already filled but not playing, can now have its gain changed without rewriting the queued samples. Both coefficients change under one existing Rust mixer lock, at consumption time, without resetting the clock. Stereo balance, OpenSL mono equal-power panning and Java per-channel linear gain are different operations. OpenSL behavior is unchanged.

The public [Android AudioTrack reference](https://developer.android.com/reference/android/media/AudioTrack#setStereoVolume(float,float)) specifies linear left and right gains; [the framework implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/media/java/android/media/AudioTrack.java) independently clamps each, rejects NaN, and implements the scalar call as replacement of both. The Rust path checks source state first, clamps values to 0–1, rejects NaN with an IllegalArgumentException without changing either side, and returns invalid operation when a stereo-capable helper is absent instead of reporting success. The older optional plugin interface and scalar-only fallback are preserved.

## Measured application output

The ordinary ARMR CLI imported the same ARM64 APK for the old release and the candidate, then ran real guest JNI calls against the device. The application queued 48 identical signed-16 stereo frames per segment **before** setting gains. Captured separately at the Linux virtual 44.1 kHz stereo output:

| Segment | Requested operation | Exact frames in old DN | Exact frames in DO |
|---|---|---:|---:|
| 1 | Left 0.375, right 0.6875, followed by invalid NaN request | 0 | 48 |
| 2 | Left −3 and right 2 (clamped to 0 and 1) | 0 | 48 |
| 3 | Scalar 0.4375, replacing both old values | 0 | 48 |

DO produced all three in order with no stray unscaled marker. DN emitted 96 unscaled marker frames, failed three app checks, and exited 8. DO passed 439 native checks and the mixed Android APK passed 445. The independent preexisting float-tape control still captured exactly 128 frames of marker A, followed by 64 of B. Mono/mono-downmix coefficients, no partial update on a failed set and closed handles were also checked separately in the Rust mixer. Device-disabled AudioTrack remains unavailable. **No physical speakers or Windows runtime were used here.** Windows is a separate hardware trial; nothing here adds fully general Java audio, a microphone or real Google services.

Run `./Run-Demo.sh --headless` or `./Run-Declaration-Metadata.sh --headless` from the Linux package. To repeat the independent capture, with NumPy and ALSA, run `python3 tests/game/qa/observe_float_audio.py "$PWD" /tmp/new-unique-capture --channel-gains`. It uses an isolated null/file device, starts the actual app, and does not modify system audio configuration or record a microphone.
