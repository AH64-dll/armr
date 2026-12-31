# AV: NativeActivity import from a universal APK set

The ordinary local import accepts a canonical bundletool universal `.apks` for an existing NativeActivity profile. It stages the one complete inner APK in the import transaction, then applies the established direct-APK manifest/package/library/managed-code checks. The native runtime independently validates the staged app. The wrapper's TOC does not get installed in the app.

The supported form contains exactly two root files: `toc.pb` and `universal.apk`. Both pass bounded ZIP and length/CRC verification, including DEFLATE or STORED streams. The nested APK streams into an exclusively created file (0600 on Unix). The TOC is opaque, not a device selector or signature check. Limits are 4 MiB for the TOC and 1 GiB for the nested APK. Existing non-NativeActivity profile split flows are unchanged. No arbitrary APK auto-registration, feature/device selection, signature authentication, Play account or broad compatibility claim.

## Hands-on local Linux evidence

- [Official Android bundletool](https://developer.android.com/tools/bundletool), [Google release 1.18.3](https://github.com/google/bundletool/releases/tag/1.18.3), JAR SHA-256 `a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29`. `examples/signal_garden/build_universal.py` used its Linux AAPT2, Debian's Android framework resource table, our own manifest, NDK library and palette. Actual `build-bundle` then `build-apks --mode=universal` produced an unsigned local example (92-byte TOC, 9,683-byte inner APK). No commercial APK, keys or Google services included.
- Previous AU launcher rejected the same set. AV imported five files, the real Linux CLI launched the game and returned to Ready. The matching recompiled host completed 99 frames and restored visit two. Captured frame: 1280×720, with genuine green game geometry at RGB(18,165,137).
- Four refused force-imports: multi-APK, extra member, an unavailable required Android library and an incompatible inner APK. The actual installed game and game-created save hashes stayed unchanged in every case; the transaction left no failed lock.
- 32 touched-package Rust tests passed, one ignored. Strict Linux Clippy/release build and x64 Windows Rust type-check. No real Windows launch, commercial games or physical display was tested.
- Try on a clean extraction: `./armr-signal-garden.sh import signal_garden examples/signal_garden/signal_garden.apks`, `./Run-Signal-Garden.sh --headless`, then `./armr-signal-garden.sh list`. The app's actual frame is written under `demo-output`.
