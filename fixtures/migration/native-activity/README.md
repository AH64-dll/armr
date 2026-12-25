# Owned acceptance app (no commercial APK)

A minimal actual Android `android.app.NativeActivity`, not a mock GPU screenshot or application from a store. No Java/Dex classes, account, permission, service, network, sound, or image is required. Its two backend variants use an EGL window surface (ES2) or a CPU-written RGBA native window. Each draws a colored field and two asymmetric corner markers, and changes the field once per touch-up. Its only saved state is a five-byte versioned phase flag. The reference display may include system bars: inspect the **activity content**.

With the SDK license accepted by its owner and these components already installed (`platforms;android-35`, `build-tools;35.0.0`, `ndk;27.2.12479018`), run:

    python fixtures/migration/native-activity/build_apk.py --sdk /path/to/android-sdk --renderer egl --out /tmp/armr-fixture.apk

Use `--renderer window` for the separate CPU-buffer variant. The two packages have distinct IDs. The legacy C++ `native_gles.cpp` lock/unlock callbacks acknowledge without posting a real CPU buffer; CPU-buffer support is an **open gap**, not existing baseline parity. EGL is the first candidate for comparing guest-drawn output.

The recipe uses NDK Clang/API 26, AAPT2 to produce a real binary manifest, a stored native SO and 16 KiB-aware zip alignment. It refuses to overwrite its destination and does not install, remote-publish or sign the app. For a genuine Android-device reference, use an authorized disposable test device and locally signed debug copy; never put keystores, build caches or APKs in this repository. No automatic SDK/license acceptance. See [NDK native lifecycle callbacks](https://developer.android.com/ndk/reference/struct/a-native-activity-callbacks), [AAPT2](https://developer.android.com/tools/aapt2), [zipalign](https://developer.android.com/tools/zipalign).

Acceptance on the real main launch path (per platform): import and launch the actual fixture; first visible field center RGB **22,84,151**; top-left quarter yellow **245,226,74**, bottom-right purple **199,52,160**. One press and release changes center to **201,85,38**; subsequent release toggles back. Background/resume and recreation with a real saved-state bundle preserve the correct phase; initiating a brand-new instance without saved state starts blue. After Stop no more target callbacks/frames. Note paused time, host backend, package/host SHAs and hardware; a launcher screenshot, static readback, or host unit test is not this acceptance.

The pure C pixel oracle is separately checkable without the NDK:

    cc -std=c11 -Wall -Wextra -Werror fixtures/migration/native-activity/pattern_test.c -o /tmp/pattern-test
    /tmp/pattern-test

This verifies orientation, phase colors, padding and invalid stride only; do not report a built APK or a successful Android session from that test. The C oracle does not call EGL or OpenSL ES, verify a real Android lifecycle, or play sound.

For validation on a supported machine, save four **independently captured**, top-down RGB8 content frames without scaling, overlays, system bars or a color transform: initial blue, after one touch-up orange, after lifecycle restore still orange, after a second touch-up blue. Losslessly convert each to a basic binary PPM (P6, no comments) and run from repo root:

    python tests/migration/activity_frames.py --initial 1.ppm --after-up 2.ppm --restored 3.ppm --after-second-up 4.ppm

The checker verifies every pixel, including asymmetric markers, integer corner boundaries and content sizes, emits dimensions and raw RGB SHA-256s, and fails on swapped phases, flipped rows, malformed frames or trailing bytes. Keep separate receipts identifying the actual APK SHA, host executable, device, capture method, input timing, lifecycle events and Stop behavior; pixels supplied to a verifier are **not authentication or proof of any of those**. For color-managed or scaled screenshots use an unaltered content-surface capture and report desktop-display behavior separately, rather than silently accepting deviations. To test the verifier itself, run `python tests/migration/activity_frames_test.py`; that uses tiny hand-authored inputs, never proof of app execution.

### SDK-independent unsigned package staging control

When no authorized SDK installation is available, the deliberately small `build_unsigned_fixture.py` encodes this fixture's source manifest as ordinary Android binary XML and packages a **self-authored** little-endian ARM64 ET_DYN selected by the engineer. It also includes two tiny original binary/text assets and preserves 16 KiB local-header alignment of the stored native library. Both UTF8/UTF16 string pools and stored/deflated metadata/assets are supported. The manifest attribute IDs and layout follow the public Android definitions in [public-final.xml](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/core/res/res/values/public-final.xml) and [ResourceTypes.h](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/libs/androidfw/include/androidfw/ResourceTypes.h). The generator is our original implementation, not an Android packaging tool.

    python fixtures/migration/native-activity/build_unsigned_fixture.py --trusted-owned-elf /tmp/owned-fixture.so --storage deflate --out /tmp/armr-staging-fixture.apk
    python tests/migration/unsigned_package_test.py

The latter independently decodes every generated element, attribute, resource-map and string-pool reference to match the plain source manifest; it checks reproducible ZIP bytes, CRC detection through Python's ZIP reader, a genuinely aligned ELF payload and the two assets. It uses the existing arithmetic-only ELF as inert staging payload, not a NativeActivity substitute. A real native fixture should export **ANativeActivity_onCreate** and be built with the appropriate Android ABI, with the native entry point and dependency route verified separately. This package recipe does not produce a signed or SDK-validated Android application and never installs it. Treat its output exclusively as owned ARMR import/staging test input. Do not check the generated APK, SO, signing material or external APK contents into Git.

The SDK-independent generator also has an optional **fixed two-module process TLS and asset fixture**: pass `--trusted-owned-elf <original process-TLS asset root.so> --trusted-owned-helper <original libarmrprocess.so>` to add exactly `lib/arm64-v8a/libarmrprocess.so`. It refuses the helper option unless both ELF hashes match the documented, independently built original two-module fixture. Both libraries remain stored at 16 KiB-aligned local ZIP payload positions. The default package generation is unchanged. This creates five owned entries (manifest, two assets, two libraries) for explicit staged process-lifecycle validation only; it does not authorize opening a real APK's libraries automatically.
