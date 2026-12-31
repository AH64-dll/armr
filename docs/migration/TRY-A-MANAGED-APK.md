# Try an eligible Java APK without creating its profile manually

This is the local **headless Java Activity** route, not the native graphics route. Preparing an APK reads its launch Activity and manifest package from the actual file, checks its DEX bytecode layouts, and imports it into a brand-new library. Nothing runs until a separate explicit launch. The prepared copy's package, Activity and layout are checked again. No APK, file or account is uploaded.

**Linux**, in the extracted development package:

```sh
./Try-Managed-APK.sh prepare ./examples/managed_lantern/atelier.apk "./My Java library"
ARMR_RESOURCE_LOCALE=ar-EG ./Try-Managed-APK.sh run --trusted-owned-apk "./My Java library"
./Try-Managed-APK.sh prepare ./examples/managed_lantern/afterglow.apk "./Cleanup"
./Try-Managed-APK.sh run --trusted-owned-apk "./Cleanup" --int-extra close 0
```

**Windows PowerShell** (x64 CLI cross-built, not run on Windows):

```powershell
.\Try-Managed-APK.ps1 -Apk '.\examples\managed_lantern\afterglow.apk' -NewLibrary '.\Cleanup'
.\Try-Managed-APK.ps1 -Library '.\Cleanup' -RunTrustedOwnedApp -ExtraName close -ExtraValue 0
```

No graphics libraries are required by this managed path. For an eligible **native** Android APK use the separate [Try-Local-APK helper](TRY-A-LOCAL-APK.md). Neither route uses the other as a silent fallback. Use a fresh output directory; existing libraries, installation data and saves are not replaced.

The runtime is a bounded Rust interpreter for a small direct, DEX-only Activity and selected framework methods. A successful structural report is not proof that all branches will run. Other apps may require arbitrary Java bytecode, Android UI, multidex, native code, system services or Play services and remain unsupported. Signatures are not verified. Launch only a local APK you trust. The bundled Afterglow, Atelier, Ink and Counter fixtures were all prepared under new names, then actually run using this helper on Linux.

An eligible Java Activity can now attach a real, opaque base View. [Show its window or save its pixels](MANAGED-SOFTWARE-VIEW.md).
