# Native entry is not Java library loading

These original unsigned ARM64 Android APKs all declare the platform's NativeActivity, no Java application code, and the same native entry. Their root and dependency also export optional JNI_OnLoad hooks **for a different loading route**. All five should draw the Packet Reader's amber and blue halves in this direct route; a red image means that an unwanted callback ran. Varying what an *uncalled* callback would return must not change a direct Activity launch.

Linux, from the package's root:

    ./Try-Local-APK.sh prepare examples/android_jni_load/legacy12.apk ./jni-library owner
    ./Try-Local-APK.sh run --trusted-local-app ./jni-library --headless

Windows, after the standard dependency setup (cross-built; not verified on Windows):

    .\Try-Local-APK.ps1 -Apk .\examples\android_jni_load\legacy12.apk -NewLibrary .\jni-library -Presentation owner
    .\Try-Local-APK.ps1 -Library .\jni-library -RunTrustedApp -Quick

To rebuild all five from the editable source, using the Android NDK and SDK tools:

    python3 examples/android_jni_load/build.py --ndk /path/to/ndk --aapt2 /path/to/aapt2 --framework /path/to/android.jar --out ./new-apks

The separate C++ host check deliberately requests ARMR's legacy explicit JNI loading of those same two compiled ARM64 shared objects. It is an oracle for that route only; it isn't an Android app or full Java class loader.
