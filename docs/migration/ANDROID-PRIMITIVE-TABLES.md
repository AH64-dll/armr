# DP — Android Java tables and catchable array failures

In the ordinary local managed-APK launcher, Rust now executes a Java app that keeps its map colors, elevations and walkability in its own compiled Android data tables. There are no special app names, selected colors, fault-case branches or bitmap overrides in the runtime.

- This bounded route supports one-dimensional int, short, byte, char and boolean arrays. It handles type-matched get/put, Java narrowing, sign or zero extension, initialization from little-endian DEX payloads, aliasing, overlapping copies, and whole-range validation. The total guest array store is still bounded at 256 objects and 262,144 elements. Long, float, double and reference arrays, arbitrary DEX instructions and full ART are **not** implied.
- Aligned `fill-array-data` payloads are non-executable. Their length, element width, target boundary and destination range are checked; invalid data is never treated as Java calls. This is separate from requested Java exceptions: actual null arrays, negative lengths, invalid dynamic indices and incompatible primitive array copies can run app-declared catch blocks. An unsupported operation or invalid bytecode still fails. See the [Android bytecode format and payload layouts](https://source.android.com/docs/core/runtime/dalvik-bytecode).
- The original Trail Map was built using javac and official D8, not hand-encoded. Its exact APK was refused by the DO launcher at opcode 0x26. DP imports and runs it. Six different in-/out-of-range input colors produced the expected 640×360 content; across eight input runs **all 230,400 pixels per capture** matched the independently computed colors. The app's own logs reported open, closed or outside correctly. The map exercised overlapping copies. A second D8 application exercised a normal copy and four typed error paths; it handled wrong primitive component even with a zero-count copy, negative dimension, null destination and out-of-bounds through the `IndexOutOfBoundsException` superclass.
- Regression: the original int-array Ink Palette still computes checksum 23; the existing missing-package Play-services example still runs its own offline fallback (no actual Google provider); the unmodified publisher's localized Arabic TextView is byte-identical to the previous Linux capture. Native host implementation and audio plugin are unchanged from DO. Windows is a matched cross-build, not live Windows verification. This is a guest code capability, not commercial compatibility or performance evidence.

From a fresh extracted Linux development package:
```sh
./Try-Managed-APK.sh prepare ./examples/trail_map/trail-map.apk ./trail
./Try-Managed-APK.sh run --trusted-owned-apk ./trail --int-extra tile 8 --capture-view trail-8.bmp
./Try-Managed-APK.sh prepare ./examples/trail_map/trail-errors.apk ./trail-errors
./Try-Managed-APK.sh run --trusted-owned-apk ./trail-errors --int-extra case 2 --int-extra size -4
```
Original Java source and build recipe are in `fixtures/migration/dex-activity/` in the editable source. The sample APKs do not contain Google framework libraries or signing secrets.
