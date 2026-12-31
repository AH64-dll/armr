# BJ: real Java wall and elapsed time in the headless Rust Activity pilot

A genuine javac/D8-built Android Activity calls `System.nanoTime()`, records
`System.currentTimeMillis()`, then reads `nanoTime()` again. It subtracts the
64-bit readings, converts an Intent int extra into a Java long, multiplies by
1000, and compares the wall reading to a ten-second window. A current caller
timestamp logs **Wall and elapsed validated** and finishes. Zero/stale input
logs **Outside supplied window** and leaves the Activity created.

```sh
./Run-Clock-Lantern.sh
./Run-Clock-Lantern.sh 0
```

BI refused this same APK at the first DEX move-result-wide. BJ uses the OS
wall clock for Unix milliseconds, a process-local monotonic clock for Java
nanoseconds (arbitrary origin), and real paired DEX registers for signed i64
results, constants, conversions, comparison, moves, and wrapping add/sub/mul.
Invalid/split register pairs are rejected, not treated as zero, object or int.
The earlier APK that simply calls and discards currentTimeMillis can now run;
the negative fixture now calls System.getenv and is correctly refused without
reading the host environment. No threads, timers, suspend semantics, general
Java long helper calling convention, ART, or Android-specific clock APIs are
claimed. Linux demo independently exercised through the standard ARMR library;
Windows CLI cross-compilation is not Windows runtime verification.

Contracts: [Java System](https://developer.android.com/reference/java/lang/System) and [AOSP Dalvik bytecode](https://source.android.com/docs/core/runtime/dalvik-bytecode).

The Windows package includes the same APK and `Run-Clock-Lantern.cmd`; it does not need the native graphics DLLs. The launcher uses Windows PowerShell only to read the current epoch second; it does not change a script or system policy. This Windows entry point is supplied for a real Windows machine, not reported as executed here.
