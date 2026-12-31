# AS: Optional Android shared libraries no longer block native launch

The previous release rejected every application-level uses-library and uses-native-library tag, even when the developer explicitly marked a library optional and its absence had no effect. Both the Rust APK importer and the independently validating native host now accept a well-formed literal name with typed android:required=false. Neither the absence of a flag (Android defaults to true), an unresolved requirement, nor a required unavailable library is accepted. Static library declarations, managed/DEX execution, DT_NEEDED/ELF linking, process restrictions and profile matching are unchanged. No class, shared library, Play service, certificate, sign-in or entitlement is invented. This is not general Google Play services support.

## Try the original app

From the extracted Linux package, use ./Run-Optional-Garden.sh --headless. That entry point keeps its own game files separate from the ordinary Signal Garden. The example declares a fictitious optional Java library and optional vendor-native library; it deliberately does not call either. To build its APK from the source checkout, run python3 examples/signal_garden/build.py --optional-libraries with the pinned Android NDK configured. ./armr.sh inspect examples/optional_garden/signal_garden_optional.apk distinguishes this declaration from actually providing either library.

## Measured

AR rejected the same owned ARM64 APK at import with “Android component/alias/library declarations require a broader runtime”. A new CLI paired with the old native runtime imported it, then the old runtime independently rejected execution. The fully matched clean AS host ran 75 frames, shut down normally, wrote a frame at 1280×720, rendered the expected green RGB(18,165,137) marker and returned to Ready. The real reimport command separately rejected all four variants (managed or native, explicit true or omitted) before overwriting the good imported manifest. The Linux CLI and native host were source-built; Windows Rust CLI type-check and strict Linux Clippy passed. No Windows execution, physical graphics or commercial game was tested. A game that calls an absent optional dependency without providing its own fallback can still fail.

Semantics: [Android uses-library](https://developer.android.com/guide/topics/manifest/uses-library-element) and [Android uses-native-library](https://developer.android.com/guide/topics/manifest/uses-native-library-element).
