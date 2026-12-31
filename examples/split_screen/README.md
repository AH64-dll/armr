# Two cameras, one Android game

This is the original, unmodified [raylib 2D split-screen example](https://github.com/raysan5/raylib/blob/c1ab645ca298a2801097931d1079b10ff7eb9df8/examples/core/core_2d_camera_split_screen.c), pinned to the same version of raylib used by this distribution. The example and engine are zlib-licensed; see the license and source header. The app uses its own two render textures, keyboard logic and coordinate grid; no screenshot, host recreation or audio track is used. The Android manifest/build wrapper is ARMR's.

**Try on Linux** from a newly extracted package:
```sh
./Try-Local-APK.sh prepare ./examples/split_screen/splitboard.apk ./my-split-screen
./Try-Local-APK.sh run --trusted-local-app ./my-split-screen
```
Use WASD for the red player, arrow keys for blue. Close the game window to return. Append `--headless` to the second command for a five-second local software-graphics run; this saves actual captured frames in the library's evidence directory. Use a new directory for the first prepare.

**Windows candidate** after normal native dependency preparation:
```powershell
.\Try-Local-APK.ps1 -Apk .\examples\split_screen\splitboard.apk -NewLibrary .\my-split-screen
.\Try-Local-APK.ps1 -Library .\my-split-screen -RunTrustedApp
```
Native Windows execution has not been verified.

The source recipe accepts the raylib subtree from examples/raylib_snake/upstream-sources, a local Android NDK, aapt2 and framework-res.apk or android.jar. It checks the upstream source hashes and builds the game locally. No hosted services or play-account access.
