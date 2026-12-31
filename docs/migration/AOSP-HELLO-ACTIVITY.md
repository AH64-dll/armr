# Run the unmodified AOSP HelloActivity on ARMR (DB)
On Linux, extract the package and run:
```sh
./Try-Managed-APK.sh prepare examples/aosp_hello/HelloActivity.apk './My Hello'
./Try-Managed-APK.sh run --trusted-owned-apk './My Hello' --interact
```
Click the editing field; type ASCII letters or press Backspace. Close the window when done.
For an unattended comparison, pass `--tap 12 15 --backspace --type-text Z --capture-view ./edited.bmp` in place of `--interact`. Do not reuse the output filename. Only run trusted APKs; preparation and execution are separate.

On Windows, extract the Windows package, then in that directory:
```powershell
.\Try-Managed-APK.ps1 -Apk .\examples\aosp_hello\HelloActivity.apk -NewLibrary '.\My Hello'
.\Try-Managed-APK.ps1 -Library '.\My Hello' -RunTrustedOwnedApp -Interact
```
These updated executables were cross-built, not run on an actual Windows desktop. This Java example doesn't require Android GPU support or the native renderer.

The original [AOSP binary](https://android.googlesource.com/platform/development/+/refs/heads/main/samples/ApiDemos/assets/HelloActivity.apk) is unmodified, blob a299fa2514b999675006a9c05e82205dc2c147fa, SHA-256 d84e553a7ead7382359cf54cbfc0b6ffec4654c4f71dc49c443eb214ffd6804a. Compare its [Java source](https://android.googlesource.com/platform/development/+/refs/heads/main/samples/HelloActivity/src/com/example/android/helloactivity/HelloActivity.java). This independently written sample and its license are in runtime packages. The project-owned complementary APK, platform-card.apk, is reproducible via fixtures/migration/dex-activity/build_d8_app.py and Android build tools.

The app executes its own DEX 038 instructions and asks Android's inflater to open its compiled layout. ARMR now resolves the app-local resource and paints its initial “Hello, World!” text, then accepts focused keyboard edits. In offscreen Linux SDL, actual texture readbacks cover all 230,400 pixels for each of the initial, focus, deletion and typed-character states. The final live readback matched a separate static edit. A second APK selected a different XML layout based on its launch input: its editable label accepted typing; its TextView ignored it. The older release refused the unmodified AOSP APK before it could show any text.

Scope: an opaque ARMR preview theme with licensed DejaVu glyphs, not a pixel reproduction of Android. Supports one full-size TextView or EditText root, local plain ASCII strings, scale-limited integer sp sizes, and bounded app-owned layouts. This is not full Android layout inflation, a DEX VM or a complete text editor. No IME, composition, input-method auto-capitalization, selection, clipboard, cursor placement, scrolling or Unicode shaping is claimed. Unsupported instructions, oversized layouts and unsupported widgets do not silently produce a successful run. No commercial-game, certification or Google sign-in claim.
