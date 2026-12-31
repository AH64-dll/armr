# DV: use package-local Java code across DEX boundaries

Some Android builds distribute their Activity and support classes among several bytecode files within the same APK. The previous Rust loader rejected every such APK before inspecting the launcher. The restricted managed runtime now links up to four canonical, consecutive root files. No system installation, online dependency or proprietary service is involved.

Try the packaged, locally built three-file Android route board:

```sh
./Try-Managed-APK.sh prepare ./examples/managed_lantern/split-desk.apk ./route-library
./Try-Managed-APK.sh run --trusted-owned-apk ./route-library --int-extra route 0 --show-view
./Try-Managed-APK.sh run --trusted-owned-apk ./route-library --int-extra route 7 --show-view
```

Each file was separately compiled with Google's D8. The launcher is in classes2.dex. It calls a palette in classes3.dex, which calls a decision helper in classes.dex; the launcher also calls that helper directly. The application's Android TextView reads “Harbour route” against a blue background or “Saffron route” against amber. These are real app decisions, not host-programmed cards.

The wire file's type, field, string and method indexes are not portable between files. During checked loading, Rust keeps exception types, code extents and method bodies in their original owner; it links method IDs by class, name and full descriptor, and translates only index operands on instruction boundaries, not immediates, jump offsets or embedded table data. The flat interpreter still applies the same private-member checks, class-initialization restrictions, opcode allowlist and execution budgets. Metadata ownership and class hierarchy are validated across the entire package.

**Local Linux evidence.** Before: normal launcher refused the identical APK before import. After: both routes reached resumed; the SDL software output matched 230,400 pixels on each launch. Independent BMP checks counted 229,899 background pixels at RGB (41,94,120) and 229,914 at (198,129,57); overlaid labels account for the rest. Reordering all three files (launcher in classes3.dex) yielded a byte-identical amber frame. Five bad variants (duplicate class, missing code, missing ordinal, nested DEX, truncated member) were refused without a new installation. The previously independently published SmallestAPK single-DEX app still launched and drew via the same unmodified user entry point.

**Boundaries.** One supported managed Activity and previously supported stateless app helper shapes; no full ART/JVM, classpath scanning, native/managed mixing via this route, dynamic DEX download, Play services, broad commercial compatibility or performance conclusion. These are 1–4 bounded root DEX 035/038 files, up to 4 MiB each and 6 MiB aggregate; supported instructions, fields, Android UI and host APIs remain explicitly limited. Windows executable is cross-built only. Existing ARM64 native-game host and fixtures are unchanged.
