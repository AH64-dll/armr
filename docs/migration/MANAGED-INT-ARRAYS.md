# BN: ordinary Java int arrays in the Rust managed Activity path

This change is independent of BM's JNI implementation. Previously an owned Java-only D8 APK stopped immediately on new-array (DEX 0x23). Its ASLR, native graphics, and audio settings cannot fix a missing managed opcode.

The bounded safe-Rust interpreter can now allocate zeroed int[], alias it, read its length, and execute aget and aput for int elements. System.arraycopy from int[] to int[] checks both ranges before mutation and preserves overlapping source values. Every launch has its own heap, capped at 256 arrays and 262,144 integers total. The offline inspector validates the concrete new-array type ID before marking the layout a candidate. Non-int types, arbitrary Java exception handlers, ART, UI and GMS are not modeled here. Reference-array copy on the JNI lane is a different, independently verified capability.

Reference: [AOSP Dalvik instruction formats and operation descriptions](https://source.android.com/docs/core/runtime/dalvik-bytecode).

## Try it

On Linux, ./Run-Ink-Palette.sh imports our genuine javac/D8-produced Android APK through the regular library and launches it. Count 5 prints “Five swatches, checksum 23” after a right-overlap copy and independent destination copy. Count 0 prints “Empty palette”; both finish their Activity. Count 3 takes the distinct “Other palette” path and does not request finish. Count -1 fails with uncaught NegativeArraySizeException; 262145 fails the explicit memory cap. This is a headless Java logic sample, not a rendered drawing or a commercial game. Windows has Run-Ink-Palette.cmd with the same real APK and cross-built Rust launcher; Windows execution is unverified.

The exact same APK failed on the BM Linux launcher with unsupported opcode 0x23. The above five outcomes were verified locally through the ordinary library launch; the manual negative cases were not counted as successful Activity completions. Independent Android drawing and native audio regression routes remain in the package.
