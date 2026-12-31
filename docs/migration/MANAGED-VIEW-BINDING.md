# DT: find and bind live Android widgets by ID

Android apps commonly fetch references after creating a layout rather than retaining every widget manually. The bounded Rust DEX route now implements Activity.findViewById and the modeled View hierarchy's findViewById. It searches the current tree parent-first in child order, independent of clipping or paint order; a child search does not see its ancestors or siblings. Missing and negative IDs return null, not an invented widget. DEX check-cast and instance-of now understand this bounded View hierarchy, including parent classes. Invalid casts and null virtual calls produce catchable guest exceptions. Arbitrary unrelated target classes and custom widgets are **not** implemented.

## Try it
From the Linux package:
```sh
./Try-Managed-APK.sh prepare ./examples/managed_lantern/boarding-board.apk ./boarding-library
./Try-Managed-APK.sh run --trusted-owned-apk ./boarding-library --interact
```
Tap the green panel to replace “Platform one” with “Boarding now.” Repeat with `--int-extra depart 1` before `--interact` and the app removes the first panel and resolves the second widget with the same ID instead. On Windows prepare with `Try-Managed-APK.ps1 -Apk .\examples\managed_lantern\boarding-board.apk -NewLibrary .\boarding-library` and use the wrapper's interactive option. This Windows CLI is cross-built only and has not been run on a Windows machine.

## What ran
Exactly the same unmodified D8-output APK previously failed before import (unsupported opcode 0x1f). With DT it caught the wrong-type cast and missing-widget null access, logged board ready, and its own onClick changed the text. Its two layout states were checked pixel-by-pixel for the independently predicted panel areas; the post-tap change was confined to the text rectangle (162,92)–(256,106), with upper limits exclusive. The software SDL presenter matched all 230,400 rendered pixels. The unchanged publisher-built SmallestAPK TextView continued to display in Arabic in the same Linux presenter. Not a full Java VM, desktop/Win32 execution result or Play Services claim.

Sources: [AOSP View traversal](https://android.googlesource.com/platform/frameworks/base/+/8360153/core/java/android/view/View.java) and [DEX bytecode](https://source.android.com/docs/core/runtime/dalvik-bytecode).
