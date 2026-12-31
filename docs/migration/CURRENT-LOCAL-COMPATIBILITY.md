EH: [direct NativeActivity vs explicit JNI library loading](ANDROID-NATIVE-LIBRARY-ENTRY.md) now follows the appropriate entry route.

EG: [inspect an original APK without installing or uploading it](CASE-SENSITIVE-APK-INVENTORY.md). Case-distinct resource names now preserve a useful local read-only report, not permission to run unsupported apps.

See [remaining first-party ownership and acceptance gates](REMAINING-NATIVE-OWNERSHIP.md).

# ARMR local handoff: status and what proves completion

**This is still a hybrid development build.** Rust is linked into the actual runtime. A cross-built .exe and a working Linux demo do not establish full platform parity. All checkpoints in this continuation stay private/local; no PR, push or hosted CI was used.

| Goal | Concrete evidence from this series | Not established / next useful check |
|---|---|---|
| First-party Rust migration | Rust CLI imports and runs the apps. CPU session/memory, ELF, Android callbacks, graphics call marshalling, audio mixing, parts of JNI and a managed Activity subset execute on real app paths. | The first-party native host still contains GLES context/dispatch, JNI framework bridges, Dynarmic integration, engine-specific game adapters, OpenSL glue, Lua host calls, workers and platform window/presentation. grep counts and test counts are not a migration percentage. The separately maintained Dynarmic translator is **not** a Rust rewrite. |
| Linux/Windows | Linux launches native graphics, managed UI and virtual audio examples through the normal ARMR CLI. Matching x64 Windows host/CLI/audio packages cross-link, and a private original prerequisite ZIP is available. | Native Windows install/launch/input/audio/GPU and shutdown on the user's machine. Linux Mesa software captures are not Windows or hardware evidence. |
| Rendering and interaction | Unmodified raylib Snake moves with input; 3D Waving Cubes, upstream Android NativeActivity, original JPEG postcard album, and bounded managed input/layout apps render. [JPEG](ANDROID-JPEG-TEXTURES.md) [Managed arrays](ANDROID-PRIMITIVE-TABLES.md) | A representative owner-selected app/game, its legitimate APK metadata, real drivers and actual sustained gameplay. Do not generalize to all Android games or all Android APIs. |
| Speed | Cached, validated mapping bounds improved one unmodified Waving Cubes workload in seven of eight paired local software-rendered trials. [Measurement conditions](CPU-SESSION-MAPPING.md) | Paired baseline/candidate frame times on the same user target and hardware. There is no measured commercial-game FPS claim. |
| Audio | Actual ARM64 apps drove virtual Linux output, including independently captured left/right queued gain changes, OpenSL, AAudio and Java AudioTrack. [Captured samples](ANDROID-QUEUED-TRACK-GAINS.md) | Real Linux audio devices, Windows WASAPI hardware, end-to-end latency or broad Android media/codec support. |
| Android services | A managed app can see its real manifest metadata, catch a missing-package exception and choose its own offline path. Stock AIDL NDK helpers now exchange typed data *inside the local process* and restore saved values. [AIDL records](NDK-AIDL-VALUES.md) | This is **not Google Play services**: no installed provider, remote Binder system, sign-in, purchases or certification is supplied or claimed. Require an authorized provider/test setup for such acceptance; report unavailable otherwise. |

**Latest migration:** [20 GLES raster-state calls](GLES-RASTER-STATE.md) and [six more including viewport/scissor](GLES-VIEWPORT-AND-SPLITSCREEN.md) now use Rust on the actual guest path. Remaining families should be moved as complete units, instead of counting symbols or adding game-specific success stubs. Verify the same independently authored application before and after. The biggest remaining source entry points include `native_gles.cpp`, `guest_jni.cpp`, `dynarmic_adapter.cpp`, `game_script.cpp` and `native_opensles.cpp` in `native-runtime/win/aarch64/`. Managed Android screens also support [binding live widgets and reacting to taps](MANAGED-VIEW-BINDING.md). Their file lengths combine guest semantics, platform/driver calls and Rust bridge glue; do not equate deleting lines with porting behavior. For app compatibility, the most informative outside input is one *authorized* representative APK, or its offline inspection report. Do not upload credentials, proprietary game files or private account details.

DV: the actual managed-app launcher links Android helpers across up to four canonical DEX members, including a launcher in a secondary file. See [normal import/run evidence and limits](MANAGED-MULTIDEX.md). This removes a packaging constraint, not the existing Activity/runtime restrictions.

DX candidate: [Rust process outcome and worker admission](RUST-PROCESS-OUTCOME.md) (source checkpoint, verify before replacing DW).

DY candidate: Rust owns Android LP64 process data objects and guest environ. See RUST-LIBC-OBJECTS.md.

DZ: [Rust-owned Bionic lifecycle and close admission](RUST-BIONIC-LIFECYCLE.md) verified on the Linux native host, including orderly refusal, retry and sealed post-close admission; owned and upstream Android guest runs passed.

EA: [Retryable app-profile shutdown](PROFILE-SHUTDOWN-RETRY.md), verified with a live foreign attachment, real guest call and unchanged Linux Android apps.

EB: [Paragraphs, English and Arabic word wrapping, and ancestor clipping in an Android TextView](MANAGED-TEXT-PARAGRAPHS.md) verified on the Linux software display.

ED: [Launch an explicitly public Android alias](ANDROID-LAUNCHER-ALIASES.md). This is a bounded managed-app entry route, not a general intent or service resolver. ED descends from stable EB.

EE: [ARM64 register counters and Android elapsed time](ARM64-GENERIC-COUNTER.md) now agree in the actual native app; this corrects the clock, not a demonstrated frame-rate benefit.

EF: [Read-only shared packet views and overlap compaction in the Rust JNI bridge](JNI-READONLY-PACKET-VIEWS.md), with independent desktop JVM behavior and an original ARM64 app.
