# Independent compatibility case: raylib Games Classics / Snake
The game logic, rendering code and Android platform glue are upstream, not tailored to pass ARMR.
Snake is by Ian Eito, Albert Martos and Ramon Santamaria. See https://github.com/raysan5/raylib-games
and https://github.com/raysan5/raylib . Both projects permit redistribution under their included zlib notices.
This fixture has no external music, media assets, or network, billing, or sign-in service. It is
not a commercial APK. The ARMR-specific files are just the manifest, runner profile and build recipe.
Supply the pinned **source** trees as SOURCE/raylib and SOURCE/raylib-games (exact revisions and
source digests in sources.json). With Android NDK r27d and an Android SDK aapt2 / android.jar:

    python3 build.py --source SOURCE --ndk NDK --aapt2 AAPT2 --android-jar ANDROID.JAR --out raysnake.apk

The unsigned single-ABI APK is for this local runtime trial, not a signed mobile release. Copy the
profile to a private ARMR_HOME/games, then use armr import raysnake raysnake.apk and armr run raysnake --wait.
This test profile automatically requests closure after four seconds. BQ supports entering the game and
steering; the stock raylib 5.5 activity times out during destruction. Do not mistake that failure for
a clean exit. See docs/migration/RAYLIB-SNAKE.md.

**BR update:** the automatic window shutdown now returns 0 on the Linux host after
real app cleanup. A separate keyboard steering + SDL window-close trial also returned
0 without killing the process. The BQ failure above is historical; see the BR section
of the migration notes for scope and the exact unchanged game digest.

**BT (Linux):** the headless launcher now saves the composited output, not
just the worker's render buffer. The original game renders at 800×450 and the
host scales it to the whole output. The copy was verified pixel-for-pixel on
software EGL; a physical Linux display and Windows runtime still need testing.
