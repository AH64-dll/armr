# ARM64 guest JNI: Stage A implementation slices

This std-only crate owns typed portable state, checked JNI descriptors, UTF-16 /
modified UTF-8, and argument decoding. On the synthetic host API, references
are opaque tokens, not guest pointers. The caller supplies the actual guest
thread, validates the real JNIEnv pointer, and provides permission-checked
guest memory. Only Java classes explicitly registered by the host are found;
no Android services, billing or certification are synthesized.

| Source slice (baseline `04f69c4`) | Rust surface | Evidence / limit |
|---|---|---|
| guest_jni.cpp, signature parsing, AArch64 va_list, guest jvalue | abi | Bounds, GP/FP save slots, stack spill, C float promotions and unpromoted A form. The mixed argument decoder has portable fixture coverage; real mixed-call coverage is still pending. |
| guest_jni.cpp, Decode/EncodeModifiedUtf8 + maximum lengths | text | Includes isolated surrogates, modified NUL, supplementary codepoints, truncated/overlong cases and both length caps. |
| Attach/Detach/GetEnv, references, local frames and pending exception | vm | Ownership/invalidation, reserved local-frame capacity, identity and exception cleanup. `ThreadKey` must come from trusted session state, not guest arguments. |
| Environment table | dispatch | Implemented within bounds: 4, 6, 13–15, 17, 19–25, 32, 163, 164, 167, 168, 171, 176, 179, 180, 228. Separate checked read/write region operations: 200, 203, 204, 208, 211, 212. Other portable calls refuse unsupported slots. See armr-native-activity for the additional backed NativeActivity dispatch routes and their individual ARM64 fixtures. |
| String chars leases (UTF-16 / modified UTF-8) | loans | Guest copy allocation; alias-aware release, exception cleanup and generation checking. The NativeActivity driver binds readonly checked guest copies, with a real UTF-16/modified-UTF8 guest test. |
| Primitive array storage | array | Byte, int and long with alias-preserving byte order, type/extent checks, checked guest destination, 64 MiB per array and bounded 256 MiB per VM. This limit is an intentional host policy. The NativeActivity driver binds writable copied element leases for these three primitive types, supporting release modes 0, COMMIT and ABORT (1 MiB per copy, 2 MiB shared guest lease heap). Object arrays, other primitive types and critical arrays are not covered. |
| desktop_jvm.cpp + guest_jni_desktop_smoke.cpp + java-stubs/isomr/Probe.java | retained C++/Java; tests/java/ProbeOracle.java | The unmodified Probe can run on desktop Java as an independent oracle. The standalone oracle is not a bridge; the separate explicitly enabled NativeActivity desktop-probe feature runs only five fixed operations of this class via a Linux OpenJDK subprocess. General in-process desktop JNI and Windows execution remain open; APK, ART and full desktop JNI parity not verified. See below for a synthetic guest JNI_OnLoad. |
| RegisterNatives / UnregisterNatives | native | Checked 24-byte guest records, bounded metadata, duplicate/invalid batch rejection before mutation, fresh/stale handles and guest executable mapping identity. NativeActivity driver now dispatches slots 215/216 and invokes an actual source-owned registered integer method under the AArch64 translator. Other signatures and general JVM callbacks remain open; guest PCs are never handed to a desktop JVM. |
| Typed static/instance methods | methods | A/V argument forms, validated receiver, declarations, parameter and result kind, reference lifetime, missing-method exception, real backend errors. Host has to define a handler; unsupported inheritance, direct variadic register form, field access and arbitrary Java methods not implemented. |
| .compat and Lua, synthesized API profiles | pending | Not equivalent to a Java VM or Android framework. Unsupported features fail, they do not return a fabricated success. |

From repo root, with a full JDK installed, compile and run the existing Java
fixture independently (use a fresh temporary output directory):

```
javac -d <fresh-directory> java-stubs/isomr/Probe.java crates/armr-jni/tests/java/ProbeOracle.java
java -cp <fresh-directory> ProbeOracle
```

A modular JDK exposing its compiler module can alternatively use
`java -m jdk.compiler/com.sun.tools.javac.Main` in place of javac. The
fixture checks initial/after-call state, singleton identity, missing method
reporting and thread-visible identity. No game or credentials are involved.
A Java-only pass must not be recorded as a guest JNI or desktop embedding
pass. JNI host specification: [function tables](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/functions.html)
and [invocation](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/invocation.html).

## Real opt-in Linux JIT fixture

`fixtures/jit-table` builds an original little-endian AArch64 ET_DYN entirely
from source bytes, relocates/maps it with `armr-elf`, and executes it on the
pinned native Dynarmic wrapper. The guest dereferences a read-only JNIEnv
and calls four table entries using BLR. RX guest trampolines yield to Rust
only at their recognized PCs; a guest RET resumes the original program. The
guest computes both string lengths; zero live refs after DeleteLocalRef is
checked. Materializing a table does **not** certify unsupported slots.
The same test ELF additionally exports a genuine JNI_OnLoad symbol. The
fixture resolves that dynamic symbol, executes its AArch64 body, lets it
call JavaVM::GetEnv and JNIEnv::GetVersion, and verifies the ABI return and
restored guest SP. A second invocation on a detached thread must return
JNI_EDETACHED and store a null output. This is a single zero-payload native
entry fixture, not a complete app startup or framework implementation.

After building the approved native wrapper for the same architecture:
```sh
RUSTFLAGS="-L native=/absolute/path/to/wrapper/lib" \
LD_LIBRARY_PATH="/absolute/path/to/wrapper/lib" \
cargo run --locked --release --offline --manifest-path crates/armr-jni/fixtures/jit-table/Cargo.toml
```
Expected: `ARMR_NATIVE_JNI_TABLE PASS slots=167,164,168,23 utf16=4 mutf8=9 references_after=0`.
Another expected line: `ARMR_NATIVE_JNI_ONLOAD PASS exported=true attached=0x00010006 detached=-2 stack_restored=true`.
This is neither a Windows test nor a game, APK, ART or production desktop JVM acceptance gate.

Later integration: `armr-native-activity` binds these tables on the checked guest main thread and handles JNI implicit scopes, GetObjectClass and JNI_OnLoad in real ARM64 calls. Its separate, deliberately narrow opt-in desktop-probe test forwards only five known signatures to the real original Java Probe in a bounded, isolated *process*, with six actual invocations from one native guest. Compared with the standalone Java oracle above, this exercises the guest→Rust→Java path, not just Java itself; it still does not verify an in-process JVM adapter, arbitrary JVM methods, ART or Android games.

The opt-in native Activity driver also handles genuine RegisterNatives and UnregisterNatives (215/216) against exact admitted executable-mapping identity, and can invoke a registered activity instance method returning an int with at most six int parameters on the actual guest CPU. The original registered-lifecycle test observes 79 for 4×21−5, validates the actual activity receiver, rejects wrong arity/unknown name and refuses the same call after the guest unregisters its class. This deliberately limited typed invocation does not dispatch arbitrary method signatures into the host JVM.

See [the generated A4 parity inventory](coverage/README.md) for a complete
named C++ baseline vs actual Rust runtime slot comparison. It overrides early
component-level scope summaries where subsequent integration added a real route.

The original ARM64 `throwable-lifecycle` fixture checks a guest GetJavaVM/GetEnv round-trip, propagation of a modeled IllegalStateException, supertype casts (including null), clearing and rethrowing the identical object. UTF-16 message storage (including encoded NUL) and thread-local state are separately covered in portable Rust tests. The supported built-in exception classes are explicit. No Java constructor invocation, arbitrary inheritance or ART stack traces. ABI reference: [Oracle JNI Functions](https://docs.oracle.com/en/java/javase/21/docs/specs/jni/functions.html).
