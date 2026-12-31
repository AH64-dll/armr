# Android callback-backed files: genuine packaged-asset loading

DE adds bionic `funopen`/`funopen64` to ARMR's Rust stdio layer. A native Android app can supply its own read, write, seek and close functions and use the result as an ordinary FILE. These functions are translated ARM64 code, not host function pointers or substitutes for the app's asset loader. Guest-owned values are passed through the normal native worker; file position, buffering, EOF, read/write errors and close state belong to each stream. A stream with no descriptor does not gain a host FD. Nested calls to another available stream are allowed; recursion on the current FILE is rejected to avoid deadlock.

## Reproduce on Linux

From a freshly unpacked development package:

    ./Try-Local-APK.sh prepare examples/raylib_pad/gamepad.apk ./ControllerAssets
    ./Try-Local-APK.sh run --trusted-local-app ./ControllerAssets --headless

The unchanged upstream raylib example now enables its standard Android file I/O, with its two original PNG assets in the APK. On the previous host **this same APK** stopped at the missing `funopen` call. The candidate runs its own read/seek/close callbacks, decodes both PNGs, reports two 800×450 RGBA GLES textures, and draws its own no-controller illustration in its Android surface. In one six-second Linux run it presented 151 frames and shut down normally. Against the previous no-file-I/O image, 293,058 of 921,600 actual composited pixels changed; the changed silhouette and the scaled original Xbox PNG alpha mask overlap by **99.26% IoU** (mid-alpha/mid-intensity masks). The sample's source and inputs are pinned in `examples/raylib_pad/sources.json`. The no-controller state is deliberate; no real Xbox/PlayStation identity is invented.

The independent visual test complements a second, self-authored Android application:

    ./Try-Local-APK.sh prepare examples/callback_streams/pulse-cookie.apk ./CookieFile
    ./Try-Local-APK.sh run --trusted-local-app ./CookieFile --headless

This probe uses short reads/writes on an application-owned memory stream, seeks back to the start, checks EOF and descriptor behavior, and closes once. It verifies that callback failures are reported instead of treated as successful reads. See the APK's `COOKIE` line. The fixture can be rebuilt with `examples/pulse_tiles/build.py --cookie-probe`. No host path, game account, network, or commercial game is used. Desktop launch omits `--headless` and displays the actual app when a compatible graphical host exists.

## Limits

Linux execution here used offscreen SDL/Mesa. The Windows executable was built for x86-64, not tried on a Windows machine. No native Windows, physical controller/speaker, game FPS, Play services, or general APK compatibility claim. This is still a mixed Rust/C++ development runtime, not full Android. It does not implement arbitrary missing stdio functions. It intentionally does not call into a guest after that guest has stopped.
