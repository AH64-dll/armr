# Original Sokol clear-sapp on Android
This directory packages floooh’s original MIT-licensed clear-sapp.c and the matching zlib-licensed Sokol release headers as an ARM64 NativeActivity. The desktop ARMR runtime is not a native Linux or Windows port of the rendering demo. Unmodified Android code creates its own guest worker, registers callback-style input, opens ES3, animates the green channel on a red background, and calls exit(0) in onDestroy. There is no audio or game logic. Pinned upstream commits, file hashes, original sources/licenses and the minimal build wrapper are listed in sources.json and build.py.

Linux development package:
    ./Try-Local-APK.sh prepare examples/sokol_clear/sokol-clear.apk /tmp/my-sokol
    ./Try-Local-APK.sh run --trusted-local-app /tmp/my-sokol --headless
For an actual desktop omit --headless, and close the window normally. Only prepare and run APKs you trust. No remote service or Google account is required.
