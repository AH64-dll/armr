# Stage A4: which baseline JNI operations are actually routed?

As of the C7 source-owned graph checkpoint, the preserved C++ source lists
**121 named JNIEnv slots** in `IsImplementedEnvironmentSlot`. On the Rust
NativeActivity path **34 are implemented within stated bounds**, **11 are
partial** (including six optional fixed desktop-Probe lookup/call slots), and
**76 have no callable implementation**. Forty distinct named slots have an
identified real ARM64 guest fixture in this inventory. Others have source,
portable-state or ABI tests, but those tests are not native parity evidence.
Neither 45/121 nor a populated 233-entry trampoline table is a game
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
thread. The portable VM has attach/detach state but real guest
AttachCurrentThread/DetachCurrentThread on a scheduled worker are still open.
Fifteen of the 16 NativeActivity callback slots have a dispatch route;
onContentRectChanged has none. The report distinguishes actual guest execution,
handler registration without a device run, and source-only routes. The create
export, JNI load/unload hooks and ELF init/fini are separate, not extra NDK
callback slots. The five-file package exercises two admitted ELF images,
bounded static startup TLS and two genuine guest asset reads; it is unsigned
and limited to exact source-known payloads.

**What still blocks parity:** no general method/field dispatch or Android
class loader, no instance creation/reflection/object arrays/weak refs end to
end, no multi-worker guest Java lifecycle, no broad ART/DEX or Android
framework. Registered Java-native calls currently expose only the checked
Activity integer-signature path for host-to-guest use. The fixed desktop Probe
is a narrow Linux subprocess, not generic JNI or Windows JVM hosting. Scripted
device/Google/entitlement success is not a substitute for real services.
Native Android/Windows behavior, arbitrary app sandboxing and game acceptance
need independent evidence before closing A4/A6. None of these counts imply
Google Play Services, certification or Windows execution.
