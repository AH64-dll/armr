# Counter Clock — an original Android ARM64 timing app
Two small APKs use the same NDK NativeActivity source. They take a CLOCK_MONOTONIC timestamp around a 40, 60 or 80 ms sleep, read the generic counter before and after, and use the counter's *own announced frequency* to calculate elapsed time. One reads CNTPCT_EL0, the other CNTVCT_EL0. The app paints the real Android native window green if all three intervals agree within the test tolerance, red if not. It does not measure FPS, touch a network, read game assets or need a Google account.

Compile with NDK r27d (clang, Android API 24), official aapt2 and Android framework resources:

    python3 build.py --ndk /path/to/android-ndk-r27d --aapt2 /path/to/aapt2 --framework /path/to/framework-res.apk --out new-apks

From a new Linux package directory:

    ./Try-Local-APK.sh prepare examples/counter_clock/counter-virtual.apk ./counter-library owner
    ./Try-Local-APK.sh run --trusted-local-app ./counter-library --headless

For physical-register mode substitute counter-physical.apk and a different fresh directory. "Physical" is an architectural guest register name and does **not** mean physical-device testing was done. The default runtime remains a trusted APK development host, not a secure Android sandbox.

Windows PowerShell from the extracted package after preparing the previously documented prerequisites:

    .\Try-Local-APK.ps1 -Apk .\examples\counter_clock\counter-virtual.apk -NewLibrary .\counter-library -Presentation owner
    .\Try-Local-APK.ps1 -Library .\counter-library -RunTrustedApp -Quick

The optional owned-CPU ABI also has the original short independent fixture owned_counter.cpp. Link it and native/dynarmic-ffi/owned.cpp against the pinned Dynarmic, fmt, mcl, Zydis and Zycore development libraries; supply the Dynarmic src include directory and C++20. It verifies both counter registers and guest-visible original instruction data. This ABI control is independent of the packaged Android app acceptance.
