# EB: paragraph-aware content in a real Android TextView

The Rust managed renderer now handles line feeds, CRLF and empty lines. It wraps on ordinary spaces and reshapes each line using paragraph-level Unicode bidi and the bundled OpenType font, rather than reversing Arabic strings or drawing isolated codepoints. Text measurement uses the view's layout width; the parent rectangle only clips the result. It has input, shaping and raster limits, and refuses unsupported cases such as an indivisible word wider than the available width. This is not the Android system's complete typesetter: automatic hyphenation, full Unicode line-break behavior, ellipsis, font fallback and platform-theme fidelity remain out of scope.

The original **Notice Board** app in the package was compiled with javac and Google's D8. On the same APK, the previous EA build refused the two-word English notice, the multiline English and Arabic notices, the soft-wrapped Arabic notice, and a child partly clipped by a narrower parent. On EB:
- All 12 positive content modes produced 640×360 frames; a 13th, deliberately overlong indivisible word remained explicitly unsupported and produced no picture.
- For the English and Arabic layouts, independent full-frame comparisons used the old version's working single-line images and line spacing derived directly from the bundled font. Soft and explicit line breaks matched, an empty line was preserved, Arabic lines stayed right-aligned, and eleven comparisons (230,400 pixels each) matched pixel-for-pixel, including LF vs CRLF and clipping without a spurious line break.
- The separate unchanged, publisher-built SmallestAPK in English and Egyptian Arabic produced the same pixels as the previous release. The owned native ARM64 app continued to pass 449 in-guest checks and normal shutdown. These confirm local software preview behavior, not Windows hardware or Android device screenshots.

From the extracted Linux package:

    ./Try-Managed-APK.sh prepare examples/notice_board/notice-board.apk ./my-notice
    ./Try-Managed-APK.sh run --trusted-owned-apk ./my-notice --int-extra mode 0 --capture-view ./english.bmp
    ./Try-Managed-APK.sh run --trusted-owned-apk ./my-notice --int-extra mode 10 --capture-view ./arabic.bmp

On Windows PowerShell, prepare as usual with Try-Managed-APK.ps1; for a particular mode, set ARMR_HOME to the prepared directory and use the Rust CLI (bin/armr.exe) to run the managed-app profile, per the launcher script. Windows was cross-built, not executed on Windows.

Source: fixtures/migration/dex-activity/notice_board.java.inc; the fixture builder accepts --variant notice-board and an official D8 classpath. The compile-time Android type declarations are not in the APK.
