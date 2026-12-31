# Raw Audio Stream: an independent Android audio workload

This is raylib's original [Raw Audio Stream](https://github.com/raysan5/raylib/blob/c1ab645ca298a2801097931d1079b10ff7eb9df8/examples/audio/audio_raw_stream.c) example. It creates a window, initializes miniaudio, registers a real streaming callback and synthesizes a single 440 Hz test tone. Holding the primary pointer changes pitch and pan. No recording, sample song, microphone, network service or user account is needed.

From an extracted Linux CI checkpoint, prepare the included app and run it on your desktop (start at low volume):

    ./Try-Local-APK.sh prepare ./examples/raw_audio/rawtone.apk "./My audio example"
    ./Try-Local-APK.sh run --trusted-local-app "./My audio example"

Use the equivalent Try-Local-APK.ps1 from PowerShell on the Windows candidate after staging its documented native dependencies. The standard --headless quick start deliberately disables sound; do not use that mode to evaluate audio. A hearing test on real speakers and a physical Windows execution are separate from virtual endpoint validation.

Source is pinned by individual SHA-256 in sources.json. Place the listed files from the specified raylib commit under a local source/raylib directory. Run with NDK r27d and a local aapt2/android.jar:

    python3 build.py --source source --ndk "$ANDROID_NDK_HOME" --aapt2 "$AAPT2" --android-jar "$ANDROID_JAR" --out rawtone.apk

The example and raylib audio code are unchanged. The ARMR-specific items are packaging and the NativeActivity manifest. The APK contains a generated sine tone, not third-party prerecorded audio. This is an independent audio integration workload, not a commercial game, a latency benchmark, or evidence of every AAudio/OpenSL feature.
