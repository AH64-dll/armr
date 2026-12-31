# raylib touch-points Android example (DC)
This is **raylib's original core_input_multitouch.c**. The packaging manifest and build instructions are ARMR's; the app loop, Android raylib platform code and NDK native_app_glue are upstream. The two positions are calculated and drawn by the guest. There is no host overlay.
- Source: https://github.com/raysan5/raylib/blob/c1ab645ca298a2801097931d1079b10ff7eb9df8/examples/core/core_input_multitouch.c
- SHA-256: 2d8024f3b41d19a93c4a1ec67bc1fc3b569ce341314c4729a01525350d28ddc6
- License: raylib zlib/libpng; see raylib-LICENSE.txt. sources.json pins each input. Stock NDK glue: Apache 2.0.
- Build: python3 build.py --source /path/containing/raylib --ndk /path/to/android-ndk-r27d --aapt2 /path/to/aapt2 --android-jar /path/to/android.jar --out ./multitouch.apk
- Prepare and run locally: `./Try-Local-APK.sh prepare examples/raylib_multitouch/multitouch.apk ./MyTouchApp worker`, then `./Try-Local-APK.sh run --trusted-local-app ./MyTouchApp`. Use a touchscreen; an ordinary mouse is still just one contact.
- An optional SDL test runner replays two process-local finger contacts through the same runtime, enabled only by deliberately building the ArmrTouchRehearsal target and choosing its offscreen host. This is not physical hardware evidence.
