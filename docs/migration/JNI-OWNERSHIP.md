# JNI 1.6 ownership inventory

Generate the current table with `python3 xtask/jni_ownership.py`, or add `--tsv` for one row per ABI slot. The script reads the live Rust slot-to-symbol table and cross-checks the native import registration. Ordered ABI identifiers are from Android NDK r27d's JNI 1.6 header. The owner column is a maintained subsystem assessment, not an inferred percentage of Java compatibility.

## Baseline at the mounted Java asset-stream checkpoint

| Table | Reserved | Dedicated handler | Explicitly unsupported |
|---|---:|---:|---:|
| JavaVM | 3 | 5 | 0 |
| JNIEnv | 4 | 122 | 107 |

The guest VM cannot shut down the host VM: DestroyJavaVM has a handler but returns JNI_ERR. The other four invocation slots call the native thread bridge and Rust-owned guest tables. Of the 122 JNIEnv registrations, 31 have Rust-owned primitive/array/string/registry state and native argument glue, 23 have mixed ownership, 64 are mixed field/method dispatch, two are native reflection adapters and two implement native policy. These groups are non-overlapping. For instance, 40/41/42 are different ABI slots even though the byte-call V form shares an integer adapter. No complete-native-Rust or complete-JVM claim follows.

* **Missing by source:** the 107 fallback slots have no dedicated implementation. Examples: all 30 nonvirtual calls, DefineClass, AllocObject, EnsureLocalCapacity, class hierarchy operations, direct buffers and the five additional primitive-array families listed in the TSV.
* **Implemented but bounded:** the generic Java call slots use Rust argument adaptation, native dispatch and individual Rust class families. AssetManager includes scoped mounted reads, not Android resource tables; its Scanner implements only particular whole-input delimiters and UTF-8. Some unmatched class calls still return a compatibility default, rather than execute Java. These are not genuine class API results. Unavailable vendor SDKs and service dependencies are distinct from unsupported JNI slots.
* **Alternative backend:** an explicitly configured desktop VM uses its own bridge, handles and classpath. Passing Rust-hosted compatibility cases is not evidence for OpenJDK or for the corresponding Android framework class. The real-JVM constructor fixture covers specific safe primitive signatures, not all constructors. The compatibility backend has no tracing GC.
* **Evidence:** the registration inventory is static, not runtime coverage. Use the owned Android guest fixtures in tests/game/src and the OpenJDK/native host smokes for verified behavior on a named platform. Unexecuted hardware/commercial titles and untested overloads are **unverified**, not inferred to fail or pass. Never count a found method ID, a default return or an Android API name as a passing test.

When a group moves, update the grouping rules/notes and named evidence in the same checkpoint, regenerate the live totals, and preserve the baseline above.

## After the typed arrays checkpoint (76d414f)

JNIEnv now has **147 dedicated handlers, 82 explicit unsupported fallbacks, 4 reserved**. JavaVM is unchanged. Boolean, char, short, float and double each gained NewArray, GetElements, ReleaseElements, GetRegion and SetRegion. There are 25 new names and 25 fewer fallback names, not 25 extra ABI slots. Rust owns distinct element types, bits, ranges and loan lifetimes; native glue maps the registered slot and projects Java exceptions; this compatibility-only path does not automatically gain support in the optional desktop JVM bridge.

Local Linux native JNI dispatch ran the 25 registered functions with global/local handles, all three release modes and critical arrays. It preserved signed zeros and NaN payloads, refused mismatched equal-width types, and finished with zero live guest allocations. The same owned ARM64 guest-side check compiled for Android and returned six successes when invoked against actual OpenJDK 21 through its normal JNI table. This is functional evidence for the named operations, not proof of overall Android application compatibility, Windows playback, or Android guest performance.

## After the optional direct-buffer and cursor checkpoints

JNIEnv now has 150 dedicated handlers, 79 explicit unsupported fallbacks and four reserved slots. Direct buffer creation, address and capacity work for bounded writable guest heap/anonymous memory, not arbitrary host pointers. On the compatibility backend, ByteBuffer position and limit, marks, current and absolute single-byte get/put, clear/flip/rewind, remaining and the read-only/direct queries use one object-identity state across handles. Expired backing storage raises a Java exception. Bulk transfers, typed views and the optional desktop JVM direct mapping are not implied. The local Linux native component used actual guest JNI dispatch and verified shared cursor identity, absolute read without advancing, signed byte roundtrip and typed errors, then shut down at zero guest allocations.

The string-region checkpoint adds four dedicated functions: GetStringRegion, GetStringUTFRegion, GetStringCritical and ReleaseStringCritical. Current JNIEnv split is 154 dedicated, 75 unsupported and 4 reserved. The local production compatibility bridge read substrings by UTF-16 code unit, including an isolated surrogate and modified-UTF8 NUL, left the following guest byte untouched, raised the typed bounds exception and released a critical copy. Desktop JVM string forwarding remains separate.

Class reflection adds GetSuperclass and IsAssignableFrom, and enables IsInstanceOf in the real desktop JVM bridge: 156 dedicated JNIEnv registrations, 73 unsupported, four reserved. Compatibility uses explicit built-in Java/Android parents, object arrays and primitive arrays, and reports unknown hierarchy rather than fabricating a parent. It does not load arbitrary DEX metadata. The local Linux guest bridge resolved the Activity superclass and Context ancestry, array variance, and deferred an unlisted class. Real OpenJDK 21, independently, resolved TreeMap’s AbstractMap parent and Map interface, not from the compatibility table. Both native sessions shut down cleanly.

### Direct ByteBuffer views and byte-array copies (local Rust migration)

The compatibility backend now handles `duplicate()` and `slice()` on an existing direct buffer. Both get new Java identities over the *same* guest allocation. A duplicate copies position, limit, and mark; a slice starts at position zero, unmarked, over the parent's remaining bytes. JNI address/capacity queries report the slice's region, including a zero-length slice at the end. The original allocation's lifetime is checked for all views; freeing it invalidates them instead of redirecting them to a reused address.

Relative `get(byte[])`, `put(byte[])`, and their offset/length overloads transfer a validated range under one heap lock. No intermediate host buffer is allocated; failure does not advance the cursor. These are **framework methods, not newly registered JNI slots**. They do not yet implement typed views, read-only views, arbitrary Android classes, or direct buffers backed by a desktop JVM.

Observed locally: a native caller of the compiled Rust JNI ABI wrote through a slice, read the byte from its parent, verified independent marks/cursors and nested and empty slices, then freed the backing store and saw every view rejected. A bulk transfer through a global byte-array alias also preserved position and data across rejected ranges. The owned game's short upload routine runs independently against OpenJDK 21 with checked JNI. Consult the integrated run receipt for actual guest platform results; the component checks do not establish game FPS or Windows device support.

### Static floating-point JNI

Six previously unregistered JNI slots (135–140) now call Rust for the exact Java Float.intBitsToFloat, Double.longBitsToDouble and Math/StrictMath abs/min/max overloads, including the native, A and V forms. Current R9-derived inventory: 162 dedicated registrations, 67 explicit unsupported, 4 reserved. Native validates the class and method, Rust decodes typed arguments (including default float-to-double C vararg promotion), and native copies the result bits to guest V0 instead of X0. Unsupported static targets and wrong return kinds are refused, not treated as successful zero values. This is not arbitrary Android Java execution or desktop JVM forwarding.

Local production Rust ABI execution observed signed zero, quiet NaN payload bits, A-frame float widths, true promoted V arguments and the direct adapter; wrong target/signature and invalid addresses were rejected. The owned ARM64 game's corresponding six-form call site passed real OpenJDK 21 checked JNI and Android NDK source compilation. Actual guest execution is tracked in the integrated engine run rather than inferred from compiler success.

### Local reference capacity and exception diagnostics

Added JNI slots 16 (ExceptionDescribe) and 26 (EnsureLocalCapacity), taking this R9-derived table to 164 dedicated registrations, 65 explicit unsupported and four reserved. The compatibility VM reserves local bookkeeping in Rust for bounded requests (up to 65,536), raises an OutOfMemoryError on reservation failure, and does not imply unlimited Java object/heap capacity. ExceptionDescribe prints an honest type/message diagnostic (not an invented Java stack trace), clears the current attachment's pending exception and mirrors the cleared guest flag. Neither operation claims optional desktop JVM support. Exception hierarchy recognizes VirtualMachineError and OutOfMemoryError.

Local callers of the compiled Rust ABI reserved and tracked 32 references, rejected an out-of-limit/attachment-zero request, and verified pending exception isolation/read/clear. Real OpenJDK checked JNI agreed on the successful capacity request and the exception clear side effect. The Android ARM64 game exercise records `jni-capacity-and-describe`; native execution evidence belongs to the integrated run.

### Android geometry values

The compatibility VM now owns genuine per-object integer Point/Rect and floating PointF/RectF fields, with zero/default, coordinate and selected typed copy constructors. The new object path decodes ordinary/promoted V arguments and true jvalue[] A form separately; copies store their own values. Newly registered slots 109 and 111 (SetIntField, SetFloatField) mutate the declared known fields. Existing GetIntField/GetFloatField read these actual values rather than returning a convenient zero. Invalid/stale/cross-thread/wrong-kind receivers and unsupported fields are explicitly refused. These APIs do not create arbitrary Java classes, support every Android overload, or execute DEX constructors.

Observed with the compiled native Rust interface: mutating an aliased Rect changed its left field to 12, while its copied Rect kept -4. PointF preserved -0 and direct-promoted inputs 4.25/-8.75; unsupported, stale, and type-mismatched fields were refused. The self-authored Android ARM64 guest fixture compiles with the pinned NDK. Actual guest execution is pending integrated build evidence. This R9-derived JNI count is 166 dedicated, 63 explicit unsupported and four reserved; two new registrations do not imply arbitrary field support.

### Java string methods, not encoding-dependent stubs

The existing JNI method dispatch now implements exact String charAt, codePointAt/codePointBefore, substring/subSequence, compareTo, startsWith (including offset), endsWith, concat and codepoint indexOf overloads on UTF-16 units. Equality and comparison recognize both legacy ordinary UTF-8 storage and modified UTF-8 as the same Java units. Slicing preserves even isolated surrogates; a full-range slice and concatenation with an empty string keep the same Java object identity. Null and bounds failures are typed Java exceptions, not a successful zero; combined output respects the existing UTF-16 size bound. The CharSequence charAt/subSequence dispatch is supported when the actual receiver is String, not arbitrary custom Java implementations.

These are new real behaviors in existing JNI call slots, not additional registrations. Local use of the compiled Rust Java-call interface verified codepoint and surrogate positions, UTF-8 versus modified UTF-8 equality and ordering, independent prefix offsets, exact sliced surrogate bytes, empty concat alias, and typed bounds/null errors. The same owned-game JNI exercise ran against OpenJDK 21 with checked JNI and compiled for ARM64. Confirm actual native guest behavior from the integrated run receipt.

### Object-array exception boundaries

The existing JNI object-array slots now distinguish ordinary Java faults from invalid native references. A known incompatible element produces ArrayStoreException; unavailable app/class ancestry remains an explicit unsupported result, not a fabricated cast decision. Bounds and negative length faults produce their typed exceptions; null array queries give a guest NullPointerException; oversized arrays produce OutOfMemoryError at the existing runtime capacity limit. Failed replacements leave the previous slot and its reference retention untouched. Invalid non-null native pointers/references continue to fail dispatch.

The compiled Rust array interface was observed refusing a known Class-to-String assignment separately from an unresolved app type; rejected replacements preserved the initial identity and bytes, and releasing the last slot released its retained identity. The same ordinary Java mismatch/bounds/negative-length scenario passed checked OpenJDK 21. Existing ELF smoke expectations now require actual typed exceptions and still require array/ref cleanup. Native ARM64 execution is tracked in the integrated run; this adds no new JNI slots.

### Whole instance Boolean call family (JNI 37–39)

The native compatibility VM now uses one Rust contract for CallBooleanMethod, V, and A. Rust validates attached reference provenance, non-static method ID, actual receiver/known hierarchy, Z result descriptor and typed argument frame. It consumes narrowed Java values (including A-form jboolean with unused union bytes) and reuses actual mounted File, preferences, Bundle, String, MotionEvent, Buffer and Scanner implementations. Only a boolean 0/1 or a genuine Java exception can return to the native scalar bridge. Handler.post/postDelayed hands the validated Runnable and nonnegative delay to the existing native registered-proxy queue; the host still owns that queue and validates its interface and capacity.

The earlier broad native branches for fake null/wrong-method false, wildcard Is*/Has* guesses and unqualified private-directory=true were removed. Known absent-provider methods report explicit class/signature-specific values, preserving absence and consent/privacy guarantees; a directory existence query inspects only its actual guest mount. Arbitrary unknown booleans are unsupported, not silently returned false or overridden by profile guesses. The optional desktop VM lacks this instance-method forwarding path and remains explicitly unsupported (its independent supported operations are unchanged). This migration does not add JNI slot numbers or imply broad DEX execution.

The compiled production Rust invocation bridge was exercised with genuine Bundle/String results, direct/V/A input, dirty-padded A jboolean, null Throwable, foreign/forged/unknown/static/wrong-return refusals, explicit no-provider states, and the validated native Runnable post handoff. Actual ARM64 and full native smoke evidence belongs to the integrated candidate. The existing game fixture additionally compares dirty-padded A and direct missing-key defaults.


### Whole instance integral call family (JNI 40–51)

CallIntMethod, CallByteMethod, CallCharMethod and CallShortMethod (direct, V, A) share one Rust contract. Distinct native V imports preserve the selected result descriptor instead of incorrectly treating byte/char/short as int. The implementation validates attached local/global references; member provenance; staticness; exact I/B/C/S return signatures; receiver hierarchy; and the true typed argument representation. The existing shared Java implementations consume those decoded values, including stateful direct ByteBuffer and mounted InputStream methods. Returned signed byte/short and unsigned char values use their exact JNI widths. Null receivers produce a typed pending exception; invalid native references and unsupported methods fail closed.

Removed the old native arbitrary unknown/invalid-method zero default, invented enum ordinal/device tier/version/display results, and generic compatibility-profile integer fallback. Existing virtual input, offline GMS-missing, UMP failure/privacy, simulated audio reporting and Android permission-denied implementations stay narrowly scoped. Unknown proprietary app methods and unverified device/permission/provider information are not implemented by this contract; prior profiles relying on synthetic integers may require real implementations. The independent desktop JVM has no instance integral forwarder. No new JNI slots or broad DEX support is asserted; the three newly distinct V import aliases are checked by exact names.

The owned app exercises persisted/negative Bundle values using real A/V/direct calls, signed shared-buffer bytes and cursor invariance, inherited Number.shortValue and UTF-16 jchar results from every call form, and A-form mounted stream reads. Actual native execution and cross-platform evidence shall be recorded separately from source inspection.


### Whole instance object call family (JNI 34–36)

One Rust contract now checks the non-static method ID, actual receiver (including JNI class references), current local/global ownership, known class hierarchy, reference result descriptor and genuine typed A/V/direct argument frames. Existing String, builder, Bundle/Intent, preferences and preference snapshots, File, URI, package metadata, graphics/input and mounted asset/ByteBuffer calls consume the decoded arguments without reconstructing a flat A-form va_list. Local aliases preserve identity without borrowing the caller's disposable handle; new references and results must satisfy the declared result class. Known class metadata can be resolved by the compatibility ClassLoader (unknown names produce ClassNotFoundException), which does not assert DEX execution. Context audio and asset access refer to existing virtual output and mounted guest assets; absent service queries, offline cloud data, and the actual no-consent error report explicit absence.

The remaining native boundary handles only a real configured guest package path, registered Handler wakeup, exact local string-store and dialog-builder string state, virtual output inventory and local HTTP task state (no network transport). Exact registered vendor script handlers receive validated decoded arguments; framework/security/provider methods cannot be replaced by generic profile or wildcard script guesses, and callback return references are checked again. The optional real desktop JVM retains its independent supported zero-argument object forwarding. The broad fabricated invalid-ID String, raw Activity pointer, default arbitrary return-class object, wildcard map/analytics/UMP builders, invented identity and unimplemented canonical-path successes are removed; proprietary game profiles relying on those old guesses need concrete behavior before they work. No new JNIEnv slot numbers, actual Google service, or arbitrary DEX class execution is claimed.

The owned app exercises genuine A-form asset-stream creation, UTF-16 slicing, class metadata lookup and missing-class rejection, and all direct/V/A builder alias paths including dirty-padded jchar. The existing native smoke keeps provenance, callback and teardown assertions while using actual Intent/Activity and known String metadata instead of invented test-only classes/method objects. Record actual integrated Linux and Windows observations separately.


### Whole instance void call family (JNI 61–63)

Native CallVoidMethod, V and A now use a Rust-owned method ID, instance/return descriptor, receiver and attachment/reference provenance contract. Actual typed arguments feed the existing Bundle, Intent, preference and mounted resource mutations. IntentFilter owns a bounded per-identity action set with real add/count/has/get, deduplicating equivalent Java UTF-16 strings; that does not register Android broadcasts. Recorded MotionEvent.recycle releases actual event data; unknown event mutators no longer return an arbitrary scalar success.

Exact native local state effects and callbacks still run through the native host's existing thread/queue/platform structures, using only the validated typed argument vector. Proxy interface allowances are narrowly limited to registered Runnable, FrameCallback, DisplayListener and offline UMP listeners and must be proven at the native proxy table. Locally recorded SDK-facing request metadata is not a network connection, permission, notification delivery, account or purchase. No generic null/unknown/static method no-ops, wildcard profile effects, silent telemetry/storage writes, fake CMP success, or unverifiable cloud deletion remain in the instance void path. The absent cloud provider raises UnsupportedOperationException. The independent desktop JVM retains real supported no-argument forwarding.

Handler.Callback binding checks the actual registered interface; sendToTarget retains the Message through the requesting JNI frame using a queue-owned global alias. The descriptor-aware callback consumer releases it after invocation, including failed invocations. A Runnable-only queue consumer must not discard typed callback arguments or invoke the wrong method. The owned guest exercises an actual registered Handler callback and verifies the Message exists after the local frame and is released after delivery. It also checks duplicate IntentFilter actions through A/V/direct and typed UMP absence with a real Activity reference. Actual integrated app results are recorded separately.

### Whole instance wide scalar call family (JNI 52–60)

CallLongMethod, CallFloatMethod and CallDoubleMethod (A/V/direct) now use one Rust type contract for method, attached local/global receiver, argument reference provenance and exact J/F/D descriptor. Typed A arguments consume literal jvalue widths; V/direct consume promoted C varargs, including Float defaults in SharedPreferences. Long returns X0 and Float/Double return the exact S0/D0 bits; null receiver or actual Java error becomes a pending Java exception and a neutral result of the correct width. The existing mounted storage, asset skip, package metadata, preferences, Bundle/Intent and boxed Number conversions use real state. MotionEvent reads recorded contact coordinates/time and the bounded virtual touch model; pointer indices other than zero are rejected and unrecorded down-time is not guessed from the current event. MotionRange has actual advertised minimum, maximum and extent; arbitrary unimplemented scalar getters are refused.

Bounded direct ByteBuffer relative and absolute get/putLong, Float and Double now manipulate its actual guest bytes in Java's default big-endian order, with shared views, independent cursors, exact bits and range/underflow/overflow errors that preserve cursor. Explicit byte-order switching and typed views remain unsupported. Existing native output-volume lookup uses actual Windows endpoint data when available; otherwise it raises UnsupportedOperationException, including Linux until a real endpoint lookup exists. Fixed RAM or DPI values, arbitrary scalar profile overrides, unimplemented invalid/unknown zero results are removed from the instance wide path. Only exact named, typed app script callbacks can handle vendor extensions; a Lua long result must be exactly representable, not silently rounded or coerced. The optional independent desktop JVM still has no wide instance forwarder.

No new JNIEnv registration numbers or generic Android support are implied. The owned app exercises all three wide return forms through real shared storage and signed-zero/double bits, inherited Number conversions and persisted preference defaults. Native ELF smoke asserts unavailable endpoint behavior and explicitly rejects an unknown audio scalar instead of counting framework absence as a zero-valued success. Actual integrated app, physical hardware and other-platform evidence remains separate.


### Whole static object call family (JNI 114–116)

All three CallStaticObjectMethod A/V/direct paths check a live attachment-owned or global class token and the exact declaring identity, static member, supported reference return descriptor, Java argument widths and reference provenance. Fresh aliases of the same compatibility class are allowed; ordinary objects, unknown or mismatched method IDs/classes, stale and unproved native references are refused. Known static Number/Uri/InputDevice/package-flag methods consume actual typed arguments. MotionEvent.obtain copies a real recorded contact; empty Java callstack arrays are backed by actual array storage, not unbacked placeholders. Thread.currentThread has a stable identity for the live attachment and distinct local aliases, removed on detach; Thread.setName may affect only that represented calling thread. The finite local symbolic orientation/offline availability/consent facades retain repeat identity and explicitly unavailable-provider behavior.

Environment storage state and local data-directory lookup use the actual scoped /data mount, not a host path or unconditional mounted claim. Version lookup reads the mounted, selected package manifest and resource-resolved version name, with typed absence; profile version no longer invents installed metadata. AdvertisingIdClient.getAdvertisingIdInfo raises IOException for the unavailable provider, not fake Info, and absent WebView/delivery/download/persistence/managed reflection factories do not produce a successful dummy object. Native proxy setup supports only known callback interfaces backed by the existing native correlation/dispatch path, validates real Class token or Class[] entries and nonzero handle, and preserves host ownership. Arbitrary DEX declaration or vendor name cannot manufacture a working callback. Exact registered app-script returns are checked again for type and provenance; no wildcard or flat-file object overrides remain in this family. The independent optional JVM retains its real no-argument static object forwarder with class identity checking.

The owned ARM64 app exercises actual mounted manifest version, static A/V/direct Thread identity after deleting the first reference, actual MotionEvent copy, typed offline advertising failure and registered Handler proxy callback via A form. Existing native ELF fixture checks unknown static call refusal rather than synthetic Probe objects, exact Runnable proxy, typed absent manifest and WebView provider while preserving legitimate local dialog and invalid receiver/cleanup checks. This migration changes no JNIEnv registration counts and does not execute arbitrary managed DEX or imply live Google integration.

### R: whole standard static primitive and void contracts (JNI 117–143)

All 24 static primitive A/V/direct slots now use one exact Rust class-token,
declaring member, descriptor, attachment and typed argument-frame contract.
Six formerly aliased narrow static direct/V import names are distinct
byte/char/short paths, not new JNI slots. Normal A reads true jvalue
widths; V and direct use promoted AAPCS64 values. Signed byte/short,
unsigned char, jint W0, jlong X0 and FP V0 retain exact bits. Supported
real behavior includes ASCII decimal/radix Byte/Short/Integer/Long parsing
(typed NumberFormatException; non-ASCII digit processing explicitly
unavailable), exact character/short reverseBytes, integer comparisons/
min/max/abs, bit count, Boolean logic/parsing, Float/Double bit conversions,
signed zero and NaN behavior. java.lang.System and Android SystemClock
use actual Rust platform Clock sources: realtime, monotonic, boot-time
and current executing host-thread CPU. No fake PSS/install timestamp,
connectivity category, arbitrary zero scalar or positive ad/service
result. Java Play availability is explicit missing when unavailable.

Static void A/V/direct shares the same Rust validation. Native code
retains actual OS guest-thread priority/name and explicit local request/
configuration effects, bounded queues for existing offline error
callbacks, and exact trusted local app script callbacks, not external SDK
initialization. No fabricated success for MAX/AdQuality, Adjust zero-ID,
or fake cloud completion. The alias-free static class dispatch plus
actual class provenance refuses wrong result descriptors and foreign/
wrong-type references. Optional desktop JVM forwarding remains explicitly
unimplemented for the static primitive/void paths (existing independent
desktop object support unchanged). Actual general managed DEX execution,
Android service IPC and Google accounts are not implied.

Live inventory: 166 dedicated, 63 unsupported, 4 reserved; 129 Rust
state/native glue, 23 mixed, 10 mixed method/field dispatch, 2 native
policy, 2 native reflection bridge. Dedicated registration counts are not
a migration percentage. Remaining 63 unsupported include the nonvirtual
family, field/monitor and other explicitly unsupported Java VM features.
Actual original native diagnostic203, separate mixed native diagnostic209
and full native ELF smoke pass. The same new game on old Q measured
100.85 ms wall and 101 ms falsely substituted "thread CPU" during a
100 ms nanosleep; R actual wall102.45 ms / current thread CPU2 ms,
mixed wall100.72 ms / CPU1 ms. This is correct clock behavior, not
an app speed gain. Real static void direct/V/A thread name effects were
observed via actual guest prctl(PR_GET_NAME), then restored; actual guest
priority and typed unavailable-provider checks passed.

## S: actual native-entered Java reference monitors

Slots 217/218 are now distinct MonitorEnter/MonitorExit handlers. The Rust
registry owns bounded object identity, FIFO contention, actual attached
thread and recursion depth. The native bridge validates the current JNIEnv
and live local/global object/class reference under the existing VM lock,
then **releases the VM lock before waiting**. Pending/held monitor identities
participate in ordinary object-payload reclamation. Null and wrong-owner
calls raise typed exceptions and return JNI_ERR; invalid or foreign handles
are refused. VM detach releases its native-entered monitors; terminal
process cancellation abandons blocked waits at bounded 10ms wake/check
intervals. The desktop JVM monitor bridge is explicitly unavailable.
There is no managed Java synchronized-code execution, arbitrary wait/notify,
or support for unknown DEX objects implied by these two slots.

The same new owned ARM64 APK failed on R's unsupported slot 217. S's real
native application and mixed native application each succeeded with
actual contended worker acquisition, two owner reentrant levels across
separate local/global aliases, wrong-owner and null exceptions, class
object identity and detach/reacquire. Normal and mixed guest passed 207
and 213 checks respectively with clean shutdown. Inventory: 168 dedicated
JNIEnv slots, 61 unsupported, four reserved; 131 Rust state/native glue,
23 mixed, 10 mixed dispatch, two native policy, two native reflection.
The total native import count is unchanged: dedicated names replace
two unsupported-slot import names. These counts are not a migration
or Android compatibility percentage.

## U: exact immutable static and modeled instance fields

Six new JNIEnv static primitive slots read actual immutable Java constants:
GetStaticByteField, Char, Short, Long, Float and Double. Existing int
and supported static String fields use the same Rust class-token/member
descriptor contract. Real Java wrapper bounds, width constants, exact
float/double minimum subnormals, infinities, canonical NaNs and Math PI/E
are modeled. No arbitrary static managed fields exist in this VM; old
placeholder vendor singleton/enum values and synthetic activity fields
were removed. Class references must be live and owned; exact descriptor
is required. Metadata-only field IDs are still not proof of arbitrary
managed declaration or execution. No static setters/final mutation.

Existing object/int/long/float/double instance reads and int/float writes
now share the Rust actual receiver and descriptor contract. There is
also GetBooleanField for actual ApplicationInfo.enabled metadata. It
takes the selected app's literal/default or invariant compiled boolean
reference, not a device user override; unresolved configured references
are unavailable. Actual Rect/Point identity values and mutable coordinates,
bounded virtual DisplayMetrics fields and supported package record projections
remain. Null receiver produces NullPointerException. Wrong/foreign class,
wrong descriptor, stale handle and static/instance mismatch are rejected.
Unsupported actual fields (e.g. unavailable installed permission records
or install time) no longer become fabricated objects or zero-valued
success; they throw UnsupportedOperationException. Projected metadata
writes likewise refuse rather than changing the mounted manifest.
No generic Java field object graph, arbitrary declared application fields
or desktop JVM field forwarding implied.

Java Build and Bionic properties now identify ARMR rather than inventing
a commercial Pixel model, vendor fingerprint, release keys, bootloader
or hardware serial. Missing fingerprint/serial/security facts are unknown
or unset. Existing nominal API compatibility profile number35/release15
remains to retain established guest interface selection, not a claim of
an actual Android OS, support for every SDK API, a certified device or
any integrity verdict. No fabricated native security properties.

Actual old T host refused the new static byte getter at unsupported slot
147. U normal/mixed original native apps pass all six added field/identity/
metadata checks, 220/226, real signed/unsigned and FP bits, same ARMR native
model and Java model, actual resource-backed boolean, typed unavailable
values and null/immutable field errors, genuine geometry mutation and
clean shutdown. CLI actual AAPT2 variants read true, false and unresolved
configured boolean; no disabled app was launched. 175 dedicated JNIEnv
slots, 54 unsupported, four reserved; 145 Rust state/native glue, 23 mixed,
three mixed dispatch, two native policy and two reflection. Seven new
dedicated names replaced unsupported slots, total runtime imports 1155.

## Z: bounded nonvirtual dispatch and allocation

Exact live class identity must match the instance member's declared
class; matching names alone do not suffice, and the receiver must be
compatible with that known modeled class. All 30 direct/V/A forms
now decode the actual four fixed GP arguments before their remaining
variadic/typed fields. Void and all nine value kinds preserve Java result
widths. Rust models exact known String, Number, Integer/Long, StringBuilder,
File and IntentFilter operations plus Object base identity/hash/class/text.
It does not treat an arbitrary virtual override as its base method.
Unmodeled or abstract base execution throws UnsupportedOperationException.
No generic managed code or desktop nonvirtual fallback.

AllocObject creates actual modeled Object or zero-initialized
Point/PointF/Rect/RectF with a fresh identity. Supported exact nonvirtual
constructors mutate the same identity; generic managed allocation and
unsupported classes are explicitly refused. Actual original ARM64 probe
exercises identity-distinct equal strings, aliases, base Java text, all
typed families and promoted/array arguments, negative-zero FP,
zero-initialized geometry and in-place constructor, deduplicated actual
IntentFilter mutations. Independent OpenJDK21 comparator confirms the
ordinary Java base identity and narrowing behavior. Actual native238 and
mixed244 checks passed on Z; same new APK failed unsupported slot67 on Y.
206 dedicated slots, 23 unsupported, four reserved; 176 Rust state/native
glue, 23 mixed method, three mixed dispatch, two native policy and two
reflection. This is exact source registration inventory, not a claim
of arbitrary method support.

## AA: real desktop field and reflection bridge (not Android ART)

The independent real desktop JVM backend now owns a bounded registry of
actual field IDs and declaring/reference-type JNI global references in
Rust. It allows public fields actually declared by the configured
application class loader; exact descriptor/staticness, actual receiver
identity/type, typed reference assignment, thread ownership and final
write refusal are checked before any real JNI access. No host pointer is
exposed to the guest. Actual Java code independently reads all mutations.
All 18 typed instance/static getter and setter variants are registered;
the previous modeled static constants and geometry/metadata field
behavior remain scoped, and arbitrary modeled fields are unavailable.

Actual reflected Method, Constructor and Field objects round-trip only
previously retained matching member tokens, with actual JVM identity
checks; native compatibility method metadata remains a distinct
restricted representation. Invalid V-argument frame rejection restored
for real desktop no-argument object and void calls. Actual compiled
ARM64 guest in fixtures/migration/desktop-fields ran against OpenJDK21
under -Xcheck:jni with matching JDK libjsig, all 16 primitive instance/static
values and two typed reference fields, actual Java readback, reflection
including global alias, missing-field exception, cleanup and the existing
actual desktop probe. Native-owned apps 238/244 and native smoke pass.
228 dedicated slots, one explicit unsupported (DefineClass) and four
reserved; 198 Rust state/native glue, 25 mixed, three mixed dispatch,
two C++ policy. Registration counts do not show full Android coverage.
No general managed Android code execution: desktop host JVM is separate,
and arbitrary DefineClass loading would cross that trust boundary.
