# Android gamepad and four-sample rendering
The scene and controller UI are raylib's upstream core_input_gamepad.c, revision c1ab645ca298a2801097931d1079b10ff7eb9df8. The guest selects hardware multisampling; no screenshot or host overlay is used. The game logic, raylib Android backend and native_app_glue sources are not patched.
- Source: https://github.com/raysan5/raylib/blob/c1ab645ca298a2801097931d1079b10ff7eb9df8/examples/core/core_input_gamepad.c
- Source checksums: sources.json. License: raylib-LICENSE.txt.
- Build (from the repository root): python3 examples/raylib_pad/build.py --source /path/to/pinned-inputs --ndk /path/to/ndk-r27d --aapt2 /path/to/aapt2 --android-jar /path/to/android.jar --out gamepad.apk
- From the Linux package: ./Try-Local-APK.sh prepare examples/raylib_pad/gamepad.apk ./MyControllerApp worker ; ./Try-Local-APK.sh run --trusted-local-app ./MyControllerApp
- Press a button or move a stick in ARMR's focused window. The independent app switches its own display from GP0: NOT DETECTED to its gamepad diagram. Standardized controller controls only; PC or console brand, haptics and Bluetooth pairing are not emulated.
- In DE, standard Android raylib file I/O is enabled. The app's own C callbacks read its two bundled 800×450 PNGs, which its own decoder uploads to GLES textures. With no controller attached, the unchanged app displays the original gray gamepad image. Reporting a standardized controller does not invent an Xbox or PlayStation manufacturer.
- DD's earlier minimal build lacked standard file I/O. See [the callback and visual evidence](../../docs/migration/ANDROID-CALLBACK-STREAMS.md) for the difference. No virtual controller is enabled by the production launcher.
