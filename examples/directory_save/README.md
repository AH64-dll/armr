# Held-directory game saves
This ARMR-owned Android NativeActivity opens its private shelf directory, creates a staging directory, **renames that directory while retaining its file descriptor**, writes an eight-byte chapter record there, publishes it into the held shelf using a relative rename, synchronizes the shelf, and then reads the saved chapter back. Subsequent launches increment the visit and show the opposite tile palette. One APK uses Android libc, the other uses the Android ARM64 raw syscall ABI. Neither path resolves against ARMR’s desktop working directory.

Build with the same NDK r27d/AAPT2 inputs as Pulse Tiles and add `--directory-save libc` or `--directory-save syscall`. A packaged example needs no SDK:
```sh
./Try-Local-APK.sh prepare ./examples/directory_save/Chapter-libc.apk ./ChapterLibrary
./Try-Local-APK.sh run --trusted-local-app ./ChapterLibrary --headless
./Try-Local-APK.sh run --trusted-local-app ./ChapterLibrary --headless
```
Use a separate empty installation directory for the raw-syscall APK. Headless output is an SDL/software display, not your physical monitor. The tiny record is stored in `saves/data/dev.armr.pulsetiles/files/shelf/chapter.bin`.
