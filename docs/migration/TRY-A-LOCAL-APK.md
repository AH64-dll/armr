# Prepare and try a trusted native Android APK

Until CG, `armr import` needed a prewritten game profile even when a binary Android manifest already named the activity, library, and entry point. The offline Rust command `prepare-native` reads this declaration, creates a separate new library, writes a bounded data-only profile and stages the APK with the existing importer. Preparation does not execute guest code or send the APK anywhere. It does **not** certify or authenticate the APK. Run only software you own or otherwise trust: this research host is not an Android security sandbox.

### Linux

Extract the archive, then run these in the extracted directory:

```sh
./Try-Local-APK.sh prepare "./my-game.apk" "./My new game"
./Try-Local-APK.sh run --trusted-local-app "./My new game"
```

Add `--headless` to the **run** command for a five-second local software-rendering trial. An independent directory in `My new game/evidence/` holds captured frames if the application actually presents one. This headless path disables audio; the desktop path does not. Keep the library for future sessions and saves. To try it without sourcing another APK, use `./examples/raylib_snake/raysnake.apk` as the first path.

### Windows

In PowerShell from the extracted package:

```powershell
.\Try-Local-APK.ps1 -Apk '.\my-game.apk' -NewLibrary '.\My new game'
.\Try-Local-APK.ps1 -Library '.\My new game' -RunTrustedApp -Quick
```

Preparation only needs the packaged CLI. Running needs the seven native dependencies in START-HERE.txt, a supported Windows machine and driver. The Windows CLI and host are cross-built, not tested on physical Windows. The default render-thread choice is `worker`, not autodetection; if the developer knows otherwise, choose `owner` or `guest_owner` at preparation time: the optional last Linux prepare argument or PowerShell `-Presentation` parameter.

### Admission and failure

A **direct APK** must declare one unambiguous literal `android.app.NativeActivity`, `android:hasCode=false`, and a supported ARM64 library actually present in the APK (literal name, Android default main, or an invariant local string reference). The existing preflight and staged manifest/ELF checks remain in force. Split APK sets, mixed Java/DEX apps, unresolved or configuration-dependent entry declarations and missing required platform services do not gain automatic support. The new path never invents imports, fakes services, silently runs code, or deletes an existing destination. If staging fails after creating a *new* directory, the error identifies that partial directory. Existing saves are not replaced.

### Evidence

With no per-game profiles supplied, Linux prepared and ran the independent Android raylib Snake, raylib Waving Cubes and Google's original NDK CPU-window example in three fresh Unicode/spaced libraries. Each showed a real 1280×720 frame (CPU or GLES), completed Android shutdown and returned Ready. Re-preparing into an existing directory was refused and a sentinel file was unchanged. A managed-only APK and a mixed native/DEX APK were refused before the destination was created. This is evidence for these examples, not arbitrary games or measured performance.
