# Stage A4: which baseline JNI operations are actually routed?

As of the C13 Java stream checkpoint, the preserved C++ source lists
**121 named JNIEnv slots** in `IsImplementedEnvironmentSlot`. On the Rust
NativeActivity path **36 are implemented within stated bounds**, **26 are
partial** (including six optional fixed desktop-Probe lookup/call slots), and
**59 have no callable implementation**. Sixty distinct named slots have an
identified real ARM64 guest fixture in this inventory. Others have source,
portable-state or ABI tests, but those tests are not native parity evidence.
Neither 62/121 nor a populated 233-entry trampoline table is a game
compatibility score. The C++ baseline also has scoped behavior and profiles;
a named C++ entry alone is not proof of real Android conformance.

[Machine-readable report](a4-jni-parity.json) lists each original name, slot,
status, scope and known end-to-end fixture, then the three named JavaVM
operations and all 16 NativeActivity callback slots. From repo root run
`python3 -B crates/armr-jni/coverage/generate.py` to check it. The generator
extracts baseline names/indices from the original pinned C++ files and checks
their hashes. Rust/evidence labels are a reviewed manifest, not inferred from a
pointer or automatically guaranteed to stay true after code edits.

**Platform/lifecycle split.** JNI GetEnv is dispatched on the serial guest
thread. The optional shared-pthread JNI route now runs actual guest AttachCurrentThread/DetachCurrentThread/GetEnv in a fixed JNI_OnLoad, with unique per-attachment environments, shared globals and automatic cleanup recorded when a worker omits detach. **Shared worker+headless NativeActivity is a separate execution mode from the serial media driver; no full desktop JVM.**
All 16 NativeActivity callback slots were actually called in the dedicated
original ARM64 `callbacks-lifecycle` fixture, including exact signed ARect
coordinates from a temporarily read-only guest mapping. An inverted rectangle
was refused without cancelling the Activity. This one synthetic lifecycle is
not general Android display, configuration service, IME, or hardware coverage. The create
export, JNI load/unload hooks and ELF init/fini are separate, not extra NDK
callback slots. The five-file package exercises two admitted ELF images,
bounded static startup TLS and two genuine guest asset reads; it is unsigned
and limited to exact source-known payloads.

**What still blocks parity:** no general method/field dispatch or Android
class loader, no general instance creation/reflection, nested reference-array bodies or weak refs end to
end, no unified graphics/NativeActivity/worker Java session, no broad ART/DEX or Android
framework. Registered Java-native calls currently expose only the checked
Activity integer-signature path for host-to-guest use. The fixed desktop Probe
is a narrow Linux subprocess, not generic JNI or Windows JVM hosting. Scripted
device/Google/entitlement success is not a substitute for real services.
Native Android/Windows behavior, arbitrary app sandboxing and game acceptance
need independent evidence before closing A4/A6. None of these counts imply
Google Play Services, certification or Windows execution.

C10 composes this worker VM subset with actual headless NativeActivity start,
resume, save and destroy callbacks in one owned AArch64 process. Class checks
cross an actual guest pthread; cancellation drains it before the Activity
reference is released. It adds no blanket JNI slot, ART, graphics or generic
Android application parity; see the shared-activity fixture for the exact
scope and the automatically checked normal/stop controls.

Restored C11 adds slots 172–174 and GetArrayLength for bounded flat reference arrays. Object identity is retained by the backing body rather than a guest reference integer, and typed errors are raised for invalid length, index, type and resource exhaustion. Reference-array bodies cannot themselves be stored as elements: without tracing collection, nested graphs could form untracked cycles. Primitive array bodies are supported as leaves. The VM-wide charge counts actual backing slots, 65,536 per array and 262,144 total.

Strings and Throwable messages now use an aggregate 8 MiB cap per VM covering actual UTF-16 backing capacity retained by references, arrays, loans or pending exceptions. All aliases share one allocation charge. NewString returns null on exhaustion with OutOfMemoryError; ThrowNew returns JNI_ERR with the same pending error. This is not a whole-process memory bound.

Recovery evidence: exact reconstructed source passed all 30 portable JNI tests and strict Linux/MSVC cross-Clippy; then actual source-owned AArch64 serial and guest pthread variants produced OA5/OA7, with typed exceptions, nested graph refused and no owners/references remaining. Reconstructed source SHA-256 22b3d2a557cffaacc84c405f2ff0716eb76356f5a73f21b3220c0153df12986d; independently pinned serial ELF c76d6fe6d0900c870a9f692c8f455cc31af1450f61bb36b81af29754458674b1 and worker 9649a3119837fa389a3d65f6a66d479ad3ef1d626b275c8ab8e4d78bf297af6f. This run was Linux only. Independent review of recovered native snapshot is separate.

C12 restores the actual serial Activity.getAssets bridge via GetMethodID and CallObjectMethod/V/A, with current inherited class, live receiver, one nonreused method-id allocator shared with other adapters, and the current checked JNIEnv object. AAssetManager_fromJava returns the same native capability as the Activity struct only for an alias of that real live Java manager. Other methods/Android framework families remain absent.

The original C12 source c731f7aae75699fed8f2acd721b5dcae8d68850a367c36cedb531350669119dd rebuilt ELF 9da03ffa800e4ef7bea17f6c008b43fb5aecdaf4d8109e061382d026cea0fbde and unsigned synthetic package c37efa6b00c71a1b7e57b4ffd25845a91e401ee918ebf7a4531f32428a7a9851 byte-for-byte after recovery. The new host implementation read both exact staged files (77 bytes), saved ff b1 4d, refused six wrong/stale capabilities, and left no references. All 24 pre-entry mutation/link/receipt tests refused; no general APK, ART, device or Windows runtime claim.

C13 adds actual scoped AssetManager.open(String) and InputStream.read(), read(byte[]), read(byte[],offset,count), available(), skip(long), close(), using direct/V/A typed integer/object/long/void calls. Every opened object aliases exactly the already-bound immutable native catalog bytes; no host file path fallback. Each VM limits active/retained stream bodies to 4096 with the same cursor and close state across aliases. Activities revoke their old stream generations. Invalid Java names/absent assets raise FileNotFoundException, closed streams IOException, null/range errors typed; unsupported methods, stale ownership and malformed ABI calls refuse rather than return fabricated success.

Exact original source-owned canary source SHA 7bec85662b5b3233dc84a5b26c58b393725cb69ed50a648f2ac46e590e992c6f, ARM64 ELF 77e7ebdb4d858179c41573d071253bfa674b507bb66102aff2296d91e3f3a9f2, unsigned fixture package SHA 198494342cafb3ac0a32be9f28e75fd484083f32ec5140786ece9e0df1cf42b8. Linux compatibility JIT guest reads both verified staged files (77 bytes), including the same native AssetManager payload; independent opens, alias cursor, array range atomicity, EOF/zero length, exception identity, typed AAPCS64 methods, and four wrong receiver/ABI/stale generation controls pass with zero references. No budget increase was necessary; fixture uses native-local automatic cleanup and whole buffer read. No broad Java/Android, proprietary APK or Windows runtime claim.
