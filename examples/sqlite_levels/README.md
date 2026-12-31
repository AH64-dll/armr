# Lunar Saves: real SQLite on an Android guest
A native Android tile scene persists its visit count, an Arabic label, and binary bytes inside its own save directory. Palette changes on each committed visit; a second database stores settings. Both databases use the same unmodified ARM64 SQLite engine compiled into a private APK library, not the host SQLite API. External extensions are disabled. The app does not require the internet or account access.

### Build the example, independently of the host
Download the public-domain [official SQLite 3.55.0 amalgamation](https://sqlite.org/2026/sqlite-amalgamation-3550000.zip). The archive's published SHA3-256 is `d1ae05ff834bde94ce8d795034d3727ea12fae09711b96703539ba580b824214`. Extract it. The helper below checks the source and header before compiling. Requires Android NDK r27d, AAPT2 and an Android platform framework.
```sh
python3 examples/sqlite_levels/build.py --ndk "$ANDROID_NDK" --aapt2 "$AAPT2" --android-jar "$ANDROID_JAR" --sqlite-source /path/to/sqlite-amalgamation-3550000 --out /tmp/LunarSaves.apk
```

On Linux use the package’s ordinary trusted local-APK flow. Run twice for two distinct saved levels:
```sh
./Try-Local-APK.sh prepare ./examples/sqlite_levels/LunarSaves.apk ./LunarLibrary
./Try-Local-APK.sh run --trusted-local-app ./LunarLibrary --headless
./Try-Local-APK.sh run --trusted-local-app ./LunarLibrary --headless
```
The headless mode uses software rendering. Without the final option ARMR requests its desktop output.

### Recovery demo (disposable library only)
After a committed visit, create a zero-length file named `interrupt-next` beside the test game's `tiles.sqlite3`, inside `LunarLibrary/saves/data/dev.armr.lunarsaves/files/`. The next run deliberately exits after flushing dirty pages but **before** commit: the host can report this intentional guest termination as a startup failure. Do not open the database in another application or delete its journal. Run the game normally once more: SQLite itself should replay the hot journal, see the last committed count, then save the next visit. An ordinary second writer which already holds the file lock leaves the game in its paused palette without consuming a visit.

This fixture exercises an app-private rollback journal on a local volume. It is not a WAL, system Android SQLite API, arbitrary filesystem, commercial APK, GMS certification, physical power-loss, or native Windows acceptance claim. The example code belongs to ARMR; SQLite is public domain: https://sqlite.org/copyright.html
