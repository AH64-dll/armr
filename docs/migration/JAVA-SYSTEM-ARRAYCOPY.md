# BM: Java System.arraycopy for live JNI arrays

A native ARM64 app can call the exact static JNI method on java/lang/System to copy ranges of arrays already owned by the Rust runtime. No serialized surrogate, native JVM dependency or host-side test shim is in the game path.

- All eight primitive array stores use a bounds-checked byte-preserving copy; overlapping aliases use memmove semantics. A copied float NaN payload, negative zero, and wide integers retain their bit patterns.
- Reference arrays retain the existing Java object identities (including null). A narrowing Object[] to String[] copy stops at the first incompatible runtime element, records ArrayStoreException, and keeps the legal prefix already stored. Unknown class ancestry is not silently treated as compatible.
- Null, non-arrays, incompatible primitive types, negatives, and out-of-bounds requests have distinct managed errors; rejected primitive copies do not mutate the destination.
- The API contract is [Java System.arraycopy](https://docs.oracle.com/en/java/javase/21/docs/api/java.base/java/lang/System.html#arraycopy(java.lang.Object,int,java.lang.Object,int,int)). This is JNI handling for the existing managed array model, not arbitrary ART or DEX execution.

## Local evidence
The same unmodified, project-owned ARM64 game APK on the previous BL host stopped at this method (exit 8). On BM the regular Linux launch and the mixed declaration fixture passed 360 and 366 guest checks respectively, including seven arraycopy checks. The portable fixture also ran against OpenJDK 21 with -Xcheck:jni using tests/game/qa/system-arraycopy-oracle.cpp (include tests/game/src and the JDK JNI includes, link libjvm); observed results agreed in all seven cases. Strict Rust Clippy passed. Linux offscreen and virtual audio evidence do not establish commercial gameplay, Windows input, performance, or physical sound.
