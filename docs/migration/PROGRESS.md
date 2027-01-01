# ARMR Rust migration — living progress ledger

## 31 December: source checkpoints and hosted builds

**Status: partial migration, not a finished product.** The public continuation branch is `astra-rust-ei-ci-20261231`. Small reviewed source checkpoints are pushed here. A change to `.ci/compile-checkpoint` opts an integration checkpoint into native Linux and Windows GitHub Actions builds. There are no per-change PRs, automatic merges to main, or binary releases from this branch. The historical local-only workflow below was superseded for this branch.

| Checkpoint | What changed | Evidence / what remains |
| --- | --- | --- |
| [EI.1](https://github.com/AH64-dll/armr/commit/0e23b41c2ed9694be4b0087aee74c6c00111e983) | Restored the source-only EH baseline and moved Android AAudio callback input planning into Rust. | [Hosted build 68](https://github.com/AH64-dll/armr/actions/runs/52975089222): Linux native core compiled; 5 of 9 host tests passed. Initial Rust jobs stopped at formatting. This is not a verified replacement for EH. |
| [EI.2](https://github.com/AH64-dll/armr/commit/8d6b6e51a62299edb48a903e1c7dca2854c573a1) | Rust now owns the callback worker's start, attachment handshake, closure and join. Fixed existing Rust formatting drift. | Pinned rustfmt check passed locally. Hosted verification batched with EI.3; no separate test-pass claim. |
| [EI.3](https://github.com/AH64-dll/armr/commit/c2ae677eb0653e087a8273385d33e4bcc4c486c5) | Rust now owns work-ticket completion and PCM scratch handling. Updated named import expectations and the JNI Activity fixture; stage the Linux audio helper before host checks. | [Hosted build 70](https://github.com/AH64-dll/armr/actions/runs/52976869890) is the integration gate, not an assumed pass. Retain GLES failure context and check the actual source-built Android app separately. |
| [Audio acceptance wiring](https://github.com/AH64-dll/armr/commit/0c424da9a735d0fcd0ce4b01fa257e68ead9b6b7) | On the next marked Linux build, execute the self-authored ARM64 callback fixture and compare exact stereo PCM at a virtual endpoint. | This check was added after build 70 was queued. No result or physical-device playback is claimed for this change yet. |
| Windows portability follow-up | Native MSVC stopped at a deprecated CRT environment read under the warnings-as-errors policy in build 68. Use the existing cross-platform environment accessor for CPU and graphics diagnostics without changing exact-1 opt-in behavior. | The compiler ran on the Windows runner. Its original build did not complete; the fix is source-reviewed, not yet compiled. |
| Rust portability follow-up | Both build-70 formatting gates passed. Fixed five reported strict-lint issues, provisioned the Linux SDL2 viewer link dependency, and added portable descriptor/signal coverage while retaining the Unix syscall test. | Previously Windows Rust tests referenced a Unix-only helper and Linux failed to link the viewer. Run the complete suites again on a marked checkpoint; no supported-platform claims yet. |
| EI.6 integration follow-up | The packaged Linux host in build 70 imported and ran the source-built ARM64 Signal Garden, captured a non-uniform 1280×720 frame at frame 18 and exited. Seven of nine native tests passed. Corrected two independent fixture assumptions: a guest query must use a guest-created program, and a read-only mount must preserve actual read permissions rather than fabricate group/world access. | New fixtures still need a hosted rerun; native Windows, commercial games, hardware devices and Google-dependent apps are not verified. |

| EI.7: hosted gate repairs | [Build 71](https://github.com/AH64-dll/armr/actions/runs/52979274200) delivered 448 matching stereo PCM frames from the actual ARM64 guest (256 blocking-write frames + three 64-frame callback blocks) to virtual Linux ALSA, ran the packaged owned guest, and passed 8/9 native Linux tests. Correct the raster fixture to require the guest's exact recoverable GLES errors and unchanged viewport/scissor state; release both directory capabilities before Windows fixture cleanup; decode the DEX array opcode from its instruction rather than passing it twice. | The pinned Rust format check passed. The new source still requires hosted Linux and Windows verification. No physical sound, commercial-game, or Windows gameplay claim. |

| EI.8: Rust owns audio callback re-entry policy | Move stream callback identity, nested restoration and per-import admission flags into Rust. The native adapter still owns the JIT and device calls. Extend the owned ARM64 guest to read its own format and attempt a forbidden synchronous close from each of its three data callbacks: it must get INVALID_STATE without hanging or losing any PCM. | Four isolated audio Rust tests passed with the pinned 1.85.1 compiler; native integration of the new guest is not yet verified. Existing runtime and device limits remain. |

| EI.9: batched cross-host verification | Build 71 stopped in Windows native compilation at the SDK min macro in Bionic diagnostic copying, before Windows app execution. Make the call macro-safe, test shader-log refusal using unchanged guest memory rather than private wording, and opt EI.7/EI.8/EI.9 into both hosted platforms. | With a Windows-style macro the exact old copy failed compilation and its replacement passed short, empty, null and zero-capacity controls. Mesa independently confirmed all five raster error codes and both unchanged states. EI.8’s adapter passed strict C++20 syntax checks. These are scoped controls, not native Windows execution. |

| EI.10: restore nested audio guest execution and continue Windows build | [Build 72](https://github.com/AH64-dll/armr/actions/runs/52985093576) passed all nine Linux native tests, both Rust workspace jobs and the packaged ARM64 scene run (six frame colors); the strengthened AAudio guest reported zero callbacks and failed its actual PCM gate. Code inspection found that the smoke executor provided no initial stack for the new non-leaf guest callback. Use the same owning stack/TLS session as production and preserve the nested getter/forbidden-close scenario, adding guest stage diagnostics. Windows native compilation progressed to GLES/OpenSL and found a missing standard include, explicit GLboolean narrowing and shadowed local names. | Fix all observed compile failures without disabling W4/WX or relaxing the exact guest PCM gate. Integrated audio and full Windows execution remain pending. |

| EI.11: strict Windows texture-upload build | [Build 73](https://github.com/AH64-dll/armr/actions/runs/52988335204) passed 9/9 Linux native checks and both Rust workspace jobs. The stackful ARM64 audio guest produced all 448 ordered stereo PCM frames at virtual ALSA (256 blocking, 192 callback); the packaged Linux runtime ran Signal Garden, sampled six colors from its 1280×720 frame and exited. Native Windows compilation stopped at MSVC C4100 in the 2D texture allocation callback. Omit the unused parameter name as in the neighboring update callback; the resolved pixels pointer and upload size still reach the same driver and diagnostic paths. | Rerun the same gates, including Windows /W4 /WX. Windows app execution, physical devices, commercial titles, and Google Play services are not established by this checkpoint. |

| EI.12: make the tested builds recoverable and enable actual automatic admission | Build 74 Linux runtime and both Rust workspace jobs passed again, but the public migration branch had intentionally suppressed artifact uploads. The two host packages will now be uploaded independently only after their existing native/owned-app gates pass. The Windows guest verification runs using the extracted, checksum-checked package. Both CLI build recipes enable the existing APK-inspection and automatic profile-generation features; test that default route separately after preserving the successful package. | Source preparation only; do not start a second native build until 74 terminates. Small local x64-header/checksum/ZIP path controls passed. The two signed upstream F-Droid pairs, Mindustry 1115→1116 and Luanti 5180000→5180001, have matching respective signers/package IDs and contain both ARM64 libraries and DEX; both require a genuine shared managed/native runtime, not a version-pinned game profile. Actual admission, game launch/input/save and upgrade have not passed. |

| EI.13: finish strict Windows native compilation and request verified artifacts | [Build 74](https://github.com/AH64-dll/armr/actions/runs/52992155305) again passed the Linux native job and both Rust workspace jobs. The Windows host compiled beyond the prior GLES adapter failure and encountered three C4456 shadowed-local warnings in native smoke source (a matrix row counter and two independent shutdown booleans). Give those scopes unique names; no assertion, warning level, or runtime behavior changes. Also normalize the PowerShell script to its original tracked LF style. | This marked checkpoint is the next hosted Linux and Windows build; artifact delivery, no-profile rendering and native Windows execution are still pending. |

| EI.14: resolve real APK parser defects and package recovery blocker | The four official F-Droid Mindustry/Luanti APKs were downloaded privately and signature/identity verified. Actual verified EH CLI refused both title pairs at shared APK-loader/execution boundaries. Correct the GNU_RELRO terminal-page envelope without mapping nonexistent bytes or weakening protection; permit bounded read-only inspection of canonical archive entries despite case-distinct Android resources while retaining strict host staging. The Linux native gate in [Build 75](https://github.com/AH64-dll/armr/actions/runs/52996685647) reached packaging after conformance and 448 exact virtual PCM frames, but a blank Cargo tree separator broke license collection. Skip only empty separators and validate exact upstream notices. | Pinned Rust isolated ELF 26/26, package 16/16; old/new real ELF parser and read-only package-library probes cover all eight actual ARM64 libraries and four package/version manifests. Cargo notice control retained 70 Linux and 74 Windows-target crate notices. See [general APK acceptance](GENERAL-APK-ACCEPTANCE.md) for inputs, blockers and real launch/update criteria. No guest game, physical-device or GMS pass. Source saved while the existing Windows build completes; no new marker yet. |

| EI.15: generic JNI native-symbol resolution and bounded build caching | Native resolution now follows the standard JNI UTF-16 escape and short/long method name contract, with explicit RegisterNatives precedence and current executable mapping identity. No arbitrary host symbol lookup or stale-binding fallback. Read unchanged DEX metadata and ELF dynamic exports from the four official APKs: Mindustry 151/151 exported Java symbols matched both versions; Luanti 53/53 both versions. Add optional pinned Windows vcpkg *public dependency only* cache, capped at 2 GiB and never part of a runtime package or a verification gate, to reduce repeated provisioning time. | Isolated armr-jni 36/36 across 12 targets; strict pinned Clippy passed for JNI, ELF and package with mapped-memory/import features. No JNI method executed from Java yet, no title launch/update, optional hosted cache not exercised. No second build marker while 75 remains active. |

| EI.16: actual case-sensitive managed layout execution | The managed importer already retains the original APK; let its bounded read-only reader accept narrowly validated case-distinct resource names and retrieve compiled layouts by exact resource-table path, not a res/layout filename heuristic. Preserve host/native extraction refusal and size budgets. The real CLI prepared and executed a deliberately altered owned flattened-layout APK that the previous version refused; its 640×360 BMP is byte-identical to the untouched owned Activity, despite a deliberately invalid lowercase sibling. | 17/17 package tests and strict pinned Clippy; native default-generated profile prepared the known owned Signal Garden and preserved a disposable marker across a same-APK reimport. The four real F-Droid APK pairs still refuse ordinary preparation (shared mixed DEX/JNI or strict staging; managed pilot 8MiB). No app upgrade or mixed-title gameplay claim. |

| EI.17: bounded DEX range invocation, callback result, Windows verification repair | Four standard Android DEX range invocation forms (virtual, super, direct and static) now use the same method lookup, argument limit and visibility rules as their existing packed forms. The AAudio pump reports an undelivered guest error callback as a failed ticket. The Windows build gate now checks the current Rust worker admission condition. | Source-reviewed and formatted against EI.16. On run 75 the native Windows executables had already been built; the stale source assertion failed afterward. No EI.17 hosted pass, package, general mixed-app execution, commercial gameplay or hardware audio is claimed. |

| EI.18: exercise both DEX call encodings through the installed CLI | Added a second encoding of the same source-authored Activity. It uses all four range call forms and registers 16–19. Both launch gates require the actual guest log and destroyed-after-finish state. A focused callback pump regression checks one failure versus one successful error notification. | Local generator: default DEX remained byte-identical to EI.16 (`d6477018…`); new 776-byte DEX `166fd36e…` differs, with all four range instructions present. Local assertion rejected incomplete log-only and state-only controls. Hosted Linux and Windows execution requested, not yet verified. |

**Next:** reconcile each host failure against the guest API contract, rerun the owned app through import and launch, and verify the audio worker against a real linked ARM64 callback. The native JIT, adapter and portions of Android remain C++; headset/speaker latency, Windows hardware, compatibility with individual commercial releases, and legitimate online Google services remain separate, unverified gates.

**Earlier evidence:** [30 December local handoff](LOCAL-2026-12-30.md), [28 December local receipts](LOCAL-2026-12-28.md), [launch and rendering](LOCAL-HANDOFF.md), and [whole-system acceptance gates](NEXT-LOCAL-GATE.md). [Read the migration plan](RUST-MIGRATION-PLAN.md).

## 2026-12-27: continuing from plan revision 3.0

Base: `b975769920673ff494e764fac477bb9c814e005d`, the reviewed JNI stack (#11) merged into #10, not into main. The owner retains merge authority. The following pull requests are independent review checkpoints; their existence does not signify that the Rust migration or compatibility milestones are complete.

| Checkpoint | Reproducible evidence | Remaining gate |
| --- | --- | --- |
| [#12: PCM playback](https://github.com/AH64-dll/armr/pull/12) | Old mixer dropped a one-frame buffer. With the fix, production C ABI through CPAL/virtual ALSA emitted exactly the two expected stereo samples; the owned Linux test-game job passed on initial head `1e64bb8`. | Physical audio, whole-game pacing, further audio APIs |
| [#13: CLI paths and imports](https://github.com/AH64-dll/armr/pull/13) | The real CLI now handles relative install/build roots after changing directory. Failed forced replacement preserves the original payload and existing saves; actual CLI checked on Linux. | Full Windows game run, interrupted-process recovery remains a manual operation |
| [#14: Play services when offline](https://github.com/AH64-dll/armr/pull/14) | Generic JNI zero is not evidence of availability: the null backend reports SERVICE_MISSING for checked signatures even without the auxiliary profiles directory. The desktop JVM and explicit profiles retain precedence. | A truthful absent-service reply is not Google sign-in, billing, certification or a Java/DEX runtime |
| [#15: graphics](https://github.com/AH64-dll/armr/pull/15) | Reuse a completed GDI framebuffer transfer for capture/metrics instead of issuing another read. Software Mesa independently matched all RGBA bytes of 921,600 pixels including alpha. | Physical GPU/GDI presentation and commercial-game FPS on each OS |
| [#16: Android JNI File](https://github.com/AH64-dll/armr/pull/16) | Rust handles supported path queries and constructors, guest CWD and null-parent/exception semantics. Rust unit and OpenJDK reference checks; owned native game assertions included. | Complete JNI/framework lifecycle/dispatch and arbitrary APKs are not supported by these cases |

CI is specific to each exact head; see each PR’s Checks tab before merging. The live C++ engine still owns substantial parts of JNI, GLES/OpenSL, scripts and the launcher. The tested Rust changes preserve the working path. No proprietary games, SDK payloads, tokens or personal data are in these checkpoints. The next gates are an integrated owned Linux ARM64 game, Windows native checks and a reproducible owner-device/game matrix; software Mesa or a virtual audio sink cannot close the hardware gates.

### Integration and continuation checkpoint

The combined tree is on [astra-resume-20261227](https://github.com/AH64-dll/armr/tree/astra-resume-20261227). [#17](https://github.com/AH64-dll/armr/pull/17) adds an actual owned Android guest to the Windows gate and runs the Linux guest from an unpacked, hash-checked CI archive. This is source/CI on the owner’s fork, not a public release.

- The first combined source passed 356 Linux Rust workspace tests, formatting and Clippy. The next source, including Intent extras, scoped JNI argument frames, GLES readback and the new build recipe, passed 361/361. Its API 24 Android ARM64 test ELF built with the official NDK r27d. Those figures are not a game-performance or Windows claim.
- Integration caught an ABI-tag collision. A guest Java exception remains tag 5; fluent local aliases and Bundle snapshots have distinct tags 6 and 7. C++ consumes named tags. Tests distinguish a real exception from successful fluent calls.
- The Linux native runtime, command and audio module build locally. On this restricted host, four of eight stock native tests passed and four stopped explicitly at `SDL could not start video: x11 not available`; standard Xvfb cannot bind a display socket here. The normal hosted Linux native job, not a substitute renderer, is the display acceptance gate. Earlier component-head jobs passed; verify the exact combined head before merging.
- The next checks exercise the actual JNI register bridge both with and without a real desktop JVM, and the **owned** Android guest through the actual CLI/host on both operating systems. An older Windows zero-payload gate does not establish that this new guest gate or a commercial game works.
- Further work remains on VM/thread lifetimes, more JNI and GLES method families, OpenSL/AAudio, the game script/launcher, device-specific timing and physical output. Online Google features are blocked on real compatible Java/DEX and a legitimate services provider; a missing-services answer is not a service implementation.

### R5: real audio, worker ownership, GLES and timing

The integrated QA pull request is [#18](https://github.com/AH64-dll/armr/pull/18). R4 (`a6de858` on GitHub) passed the actual no-display Linux/JDK JNI framework gate plus the AArch64 CPU, files, waitable timer and platform tests (5/5). On #17's separate hosted Ubuntu run [52146441587](https://github.com/AH64-dll/armr/actions/runs/52146441587), the real unpacked CLI/host ran the owned ARM64 game: 87 distinct checks, 181 frames, two touches, 146 audio-buffer callbacks, and successful detached start/stop/remove. These are exact-head results, not commercial-game or physical-device evidence.

The R5 combined source passed 374 Linux workspace Rust tests. It includes the following separately exercised live paths; a green pass of an older head does not replace CI on this head.

- The AAudio implementation accepts the supported standard, versioned imports for output PCM. An owned linked AArch64 library ran in Dynarmic and emitted exactly 256 expected stereo frames through the Rust mixer, CPAL and a Linux virtual PCM sink. Capture, callbacks, duplex, exclusive mode and actual hardware are not established.
- Rust owns VM and per-thread JNI function tables. Four concurrent worker attachments were exercised through a real desktop JDK and the compatibility backend; an invalid output pointer no longer creates an attachment. Primitive Intent and Bundle transfers now preserve absent versus allocated-empty and independent copies.
- Rust now marshals all 33 GLES 3 uniform setters. Linked shaders on software Mesa read back 33/33 GLES3 and 19/19 GLES2 setters, including real arrays/matrices. Not a Windows/physical GPU assertion.
- Host timings now measure **successful** presents and report p50/p95/p99/max intervals without dropping the boundary frame. The [measurement instructions](MEASURING-PRESENT.md) explain how to compare two equivalent runs. The owned game checks two consecutive reports. No speedup, physical 30 FPS target, Windows visual parity or universal app compatibility is claimed.

Unaffected legacy startup routes remain available. The next gates are the combined native Windows and Linux jobs on this revision, further JNI/GLES/OpenSL ownership and real host measurements. Online Google APIs remain a separate managed-runtime/provider dependency; the offline checks do not turn them on.

### R6: verified scope and remaining Windows evidence

Ubuntu CI for R4 [combined run 52148114861](https://github.com/AH64-dll/armr/actions/runs/52148114861) passed all nine native CTests. The extracted CLI/host ran the owned ARM64 APK through 118 distinct checks, 181 rendered frames, two touches, 145 OpenSL callbacks and a full detached-process lifecycle. R5's Linux native host and NDK-built AArch64 APK compiled and its five display-independent tests passed locally. Those are **not** Windows or commercial-game results.

The Windows Server 2022 packaging gate on #17 at `b16b996` ran the actual test APK but ended with **five failed guest checks**. The old summary did not retain their IDs. Git's Windows CRLF conversion changed a fixture asset from its specified 23 bytes to 24, affecting five assertions; the corrected checkout and new named-failure reporting are in [#17](https://github.com/AH64-dll/armr/pull/17). A passing rerun on the exact new head is required before attributing *all* five to that one cause. No tests were removed.

The next combined source passed 386 Linux Rust workspace tests plus strict Clippy/formatting, and the owned Android API 24 ARM64 fixture compiled. Additional production-path evidence:
- An owned ARM64 OpenSL client played a bounded PCM/WAVE region from a mounted guest FD after closing its original descriptor. Seek, EOF, stop, mono-to-stereo and source-cursor preservation were checked at a virtual Linux PCM sink (11,025 expected OpenSL frames). The retained decoder/seek epoch and feeder are Rust-owned. No arbitrary URL, MP3/AAC, microphone or physical speaker result.
- Rust now converts exact-width GLES uniform reflection results instead of unconditionally writing a fixed buffer. Real GLES2/3 shader array/matrix readback and surrounding canaries passed on software Mesa.
- Rust VM reference ownership and named desktop JVM constructors distinguish local/global/weak handles and members. Real OpenJDK verified cross-worker promotion, foreign local refusal, actual constructor results and lifetime. The compatibility backend does not implement a tracing GC. Standard Android broadcast queries with no sticky producer no longer fabricate an Intent; actual receiver delivery is unsupported.
- The exact complete Windows/Linux game matrix, host audio and frame time on representative hardware, remaining native families, arbitrary Android Java/DEX, and lawful online services are still open. Owner review/merge of the separate PR stack remains required.

## JNI (M5 step 8, in progress)

`rust-guest-jni` stacks on #10. ABI 11 links `armr-jni` into the host.
The first changes split Android fields and selected methods by class and
unify JNI table construction. The 233 environment slots include four
reserved slots, 121 implemented slots and 108 unsupported slots. Several
narrow integer calls share a handler. The import count remains 999, with
473 handlers registered directly from Rust.

The test game exercises audio flags and device IDs, signed static fields,
the Context service token, modified UTF-8 and a maximum-size UTF-16 string.
See [Java compatibility classes](../ARCHITECTURE.md#java-compatibility-classes).
At the first checkpoint, 297 workspace tests, both Clippy targets, formatting,
inventory and seven native Linux programs passed. The software GLES run
passed 53 checks with 181 frames, two touches, 144 audio callbacks and
921,600 lit pixels at frame 120. The original ELF fixture caught two
regressions during the port. Static fields reject an unrelated class,
and short malformed strings are rejected at decode time as before.

ABI 12 moves byte, int and long arrays, local frames, pending exceptions
and .compat parsing into Rust. A critical array copy previously stopped
at one MiB and overwrote three bytes beyond isCopy. The ARM64 fixture
checks the last element beyond that boundary, guard bytes, aliases,
commit and abort. It also checks local frame promotion and exception
identity. The host no longer answers unrelated long methods with a
constant asset size. Profile code can query files under guest mounts
and fill a checked long array. Commit `4a7bffe` passed 302 Rust tests, both
Clippy targets, seven Linux programs and 60 ARM64 checks. Software GLES
recorded 181 frames, 921,600 lit pixels at frame 120, two touches and 140
audio callbacks.

ABI 13 adds object array storage, typed slot updates and retention of
nested array identities after their original handles are deleted.
Reference cycles are reclaimed at shutdown. Local verification passed
303 Rust tests, both Clippy targets, formatting, inventory, seven Linux
programs and 62 ARM64 checks. The software GLES run recorded 181 frames,
921,600 lit pixels at frame 120, two touches and 142 audio callbacks.

ABI 14 moves the four handle tables, class identity lookup, alias counts,
deleted-class tracking and retained guest blocks to Rust. The ARM64
fixture compares repeated class lookups across a global alias and checks
that distinct strings with equal contents keep distinct identities.

ABI 15 moves method and field records and guest ID allocation into Rust.
Ordinary and reflected lookups share IDs. Repeated field lookups no
longer allocate new handles. Static and instance members, overloads and
members of different declaring classes remain distinct.
All four CI jobs passed at `be3f093`. Local testing passed 307 Rust tests,
seven Linux programs and 66 ARM64 checks.

ABI 16 moves class and object contents into Rust. StringBuilder and
StringBuffer append through shared object identities. Test coverage
includes an empty string, a non-ASCII UTF-16 character, embedded zero,
writes through a global alias and recovery from an array after the last
standalone reference is deleted. Local verification passed 309 Rust
tests, seven Linux programs and 68 ARM64 checks. Software GLES reported
181 frames, 921,600 lit pixels at frame 120, two touches and 142 audio
callbacks.

ABI 17 starts routing framework methods through Rust member dispatch.
Integer and Long use signed conversions on the correct call paths.
Uri.encode handles zero and surrogate pairs. Intent reads the supplied
default for missing extras. File and StatFs use the mounted filesystem
instead of returning a constant capacity for every long method. At
`37771b0` all four CI jobs passed, with 312 local Rust tests, seven
Linux programs and 73 ARM64 checks.

ABI 18 moves VM loading, reference and method ownership, thread attachment
and the desktop JNI call boundary into Rust. The Linux gate now runs the
same in-process Java probe as Windows. Added checks cover wrong receiver
types, mismatched signatures, deletion of the original class handle and
refusal to shut down with outstanding resources. The compatibility host
still needs its remaining method dispatch and lifecycle code migrated.

ABI 19 moves RegisterNatives and UnregisterNatives storage and batch
validation to Rust. The compatibility host uses the same LP64 parser as
the portable JNI driver. Replacements keep their numeric ID and advance
the generation. Resets no longer recycle stale IDs. The ARM64 fixture
checks duplicate rejection, replacement and idempotent unregister.

ABI 20 moves string input, length, character copies and release
(slots 163–170) into Rust. The ARM64 game acquires a UTF-16 copy
through a global alias, checks the one-byte isCopy output and releases
both encodings through the opposite alias. Unit tests cover stale
copies, cross-thread local access, wrong encodings and cleanup.

ABI 21 moves String.equals, String.length and MotionEvent data and
accessors to Rust. String.hashCode and isEmpty now return Java results.
Event data is reclaimed with the last alias or retained array element.
The ARM64 checks cover string comparisons, hashes, event copying,
source masks, coordinates and a timestamp wider than 32 bits.

ABI 22 moves touchscreen discovery and coordinate ranges to Rust and
removes both C++ lookup tables. The ARM64 fixture enumerates the
touchscreen, checks source filtering and reads both ranges after
deleting the device reference. Dimensions follow the default logical
surface, which is still fixed at 1280 by 720.

SharedPreferences now uses Rust member dispatch and object cleanup
without changing the ABI. The ARM64 fixture exercises independent
editors, file isolation, apply, commit, clear and removal. Preferences
remain in memory until runtime shutdown. Float, string sets, listeners
and persistent storage remain open.

## Import registry and CPU sessions (M5 step 7)

The `rust-cpu-sessions` branch stacks on #9. ABI 10 moves the symbol table,
stub generation, journal, thread-local dispatch history, AAPCS64 argument
staging, execution loop, processor allocation, guest memory routing and
profile lifecycle into Rust. The same 473 of 999 handlers run in Rust.
See [CPU sessions and import dispatch](../ARCHITECTURE.md#cpu-sessions-and-import-dispatch).

Nested calls now borrow a temporary JIT without replacing the outer
session's signal registration. A small guest stack no longer clears
memory below its allocation. Protected reads fail even when demand-zero
compatibility is enabled. The ARM64 test game exercises a mixed call
that exhausts both register banks and checks stack arguments.

All 290 workspace tests passed. Formatting, baseline inventory and Clippy
on Linux and for the Windows target also passed. All seven Linux native
tests passed. Five additional runs each of the jump and ELF fixtures passed.
The ELF fixture emitted 22 call telemetry records and 10 sort records.
The test game passed 48 checks on software GLES, including the mixed call.
It rendered 181 frames with two touches and 147 audio callbacks. The
present probe measured 921,600 lit pixels at frame 120. Restart and stop
also passed.

The old registry and session implementation files have been removed from
both build paths. Native adapters still contain substantial Dynarmic
callbacks, fault reporting, host sampling and profile integration. The
existing optional diagnostic hooks moved to `games/ctr.diagnostics.cpp`.
Commercial games, physical GPU output, audible playback and Windows
gameplay remain unverified.

## Threads and synchronization (M5 step 6)

The `rust-thread-lifecycle` branch stacks on #8. ABI 9 routes 49 more
imports to Rust, bringing the total to 473 of 999. The two old C++
implementations are gone. `native_workers.cpp` still supplies guest executor
callbacks, host attachment hooks and platform sampling for the CPU sessions.
See [guest process and thread services](../ARCHITECTURE.md#guest-process-and-thread-services).

Rust owns worker creation, join and detach rights, storage reclamation,
once initialization, guest sorting and searching, and synchronization.
A detached attribute now takes effect. An unreadable attribute pointer
returns EFAULT before a worker starts. The old test accepted an invalid
pointer and reaped a worker that should never have run.
The periodic wake cap and Lua sweep were removed. Check commercial game
behavior separately with owner-provided files. No commercial game or
Windows gameplay was tested here.

The workspace passed 277 Rust tests, formatting, inventory and Clippy on
Linux and for the Windows target. The Android test game adds checks for
compiler-generated C++ destruction before join, stack attribute round trips,
condition timeout with the lock reacquired, and semaphore counts. A Linux
sampling race exposed by the native smoke test required caching the final
thread CPU reading before its POSIX clock expires. The smoke test now delays
that read and checks detached creation and automatic storage reclamation.

## ELF loader and libdl (M5 step 5)

The `rust-elf-loader` branch replaces three C++ implementations with
`armr-elf`, Rust image and module management, and the six libdl imports.
ABI 8 brings the Rust table to 424 of 999. See [ELF loading and libdl](../ARCHITECTURE.md#elf-loading-and-libdl).

The positive GNU hash fixture now computes its bloom bit and chain from
the symbol. The bad bucket fixture still fails and the historical fixtures
remain pinned. Rust tests exercise RELRO overlap, transaction mismatch,
unsafe dependency names and handle lifetimes. The Linux ARM64 test game
adds checks for dladdr, dlclose, one-shot dlerror and calling dlsym from
a program-header iteration callback. The initial local run passed all
seven native tests and 43 game checks under software GLES. No commercial
game, physical GPU or Windows gameplay was exercised.

## Guest memory (M5 step 4)

The `rust-guest-memory` branch moves the guest heap, address space and
seven allocation imports to Rust, reaching 418 of 999. The ELF fallback
and native call sites use ABI 7. The three C++ implementations are gone.
See [guest memory](../ARCHITECTURE.md#guest-memory).

The ARM64 test game checks zeroed allocation, failed resize preservation
and both successful and invalid alignment. Unit tests cover fragmented
allocation, quarantine coalescing, access permissions and JIT slots.
The Linux suite now runs the Windows non-local jump fixture too. Its
short-buffer case caught a write that could cross a tracked allocation
into another object on the same committed page. The fallback now checks
the whole destination for overlap with live objects before writing.

### Linux guest-memory timings

Medians in ns per operation on the same x86-64 cloud Linux host. The
baseline is `79fbdb6` and the Rust build is `f0248a3`. The driver used
the public GuestHeap and GuestAddressSpace methods, linked to the
RelWithDebInfo native core and release Rust archive. Each run was pinned
to the first available CPU and used one warmup and nine measured batches.
Packed mode disables the allocator's 64-byte slack and free quarantine.

| Operation | C++ default | Rust default | C++ packed | Rust packed |
| --- | ---: | ---: | ---: | ---: |
| Cached read, 8 bytes | 29.93 | 29.47 | 29.98 | 30.14 |
| Cached write, 8 bytes | 39.12 | 32.81 | 37.90 | 30.81 |
| Checked heap read, 8 bytes | 208.80 | 79.37 | 181.65 | 76.25 |
| Address-space read, 8 bytes | 177.94 | 26.62 | 177.05 | 26.76 |
| Scattered address-space read, 8 bytes | 267.47 | 31.64 | 255.11 | 27.00 |
| Allocate and release | 1621.10 | 590.84 | 1779.81 | 240.70 |

To repeat, reserve 64 MiB at guest base `0x40000000`, allocate 16,384
blocks of 128 bytes, then a zeroed 64 KiB buffer. Cycle through that
buffer at offset `8 * (i & 8191)` for one million operations per cached
batch and 500,000 per checked or address-space batch. Use 200,000 reads
of block `(i * 8191) & 16383` for scattered access. Allocate and immediately
free `32 + (i & 127)` bytes 10,000 times per batch. Check every operation,
then drain the quarantine and verify the complete partition.

The default C++ run failed that final check after timing because free
extents remained unmerged or unindexed. The packed baseline and both
Rust runs passed. Address-space reads check committed backing and page
permissions directly. Checked heap reads also look up allocation metadata.
Cached read times overlap across runs. These measurements cover native
callbacks, not frame rates or direct JIT loads. Allocation times varied
widely on the shared CPU.

## Time, process, signals, TLS and thread state (M5 step 3)

The `rust-process-state` branch moves 68 more guest imports into
`armr-runtime`. The total is 411 of 999. The five C++ implementations
are gone. ABI 6 connects the remaining native users to the Rust tables.
See [guest process and thread services](../ARCHITECTURE.md#guest-process-and-thread-services).

Guest environments are isolated across runtimes. Thread names round-trip
through `prctl`. Signal masks exclude SIGKILL and SIGSTOP. The calendar
parser handles years relative to 1900 and the correct two-digit year pivot.
Guest-specific sleep overrides and the diagnostic that rewrote a contended
lock word were removed. Unsupported CFI validation now fails explicitly.
The native timer API and injected fixtures remain behind callbacks.

The ARM64 test game adds six checks for calendar text, guest environment,
thread naming, signal masks and pthread key isolation.

## Files and Android assets (M5 step 2)

The `rust-runtime-next` branch moves 73 file and offline socket imports
and eight asset imports to `armr-runtime`. This brings Rust to 343 of
999 imports without changing the guest symbol set. ABI version 5 shares
one Rust file system with the remaining native callers. The C++ file and
asset implementations and their POSIX includes have been removed.

The test game checks NDK asset offsets, buffered reads, traversal rejection
and the replacement of a packaged file mapping with anonymous pages.
Linux can demand-page read-only package files. Windows and mutable files
still use bounded transfers. See [the architecture](../ARCHITECTURE.md#guest-files-and-assets).
All four checks passed on pull request #5. Six Linux test programs and the
ARM64 test game passed with software GL. No commercial game was tested.

## Rust inside the runtime, the `armr` command, a test game (2026-12-26 UTC)

**Merged in pull request #4.** All four checks passed. Plan
revision 3.0.

- **`crates/armr-runtime`** is linked into the game host and implements 262
  of its 999 imports: libm, numbers, memory and strings, `printf`/`scanf`, stdio,
  locales, random numbers, properties, log, mappings, static destructors, and
  inflate. The C++ files are deleted.
- **`tests/game`**: an own arm64 game that runs in CI. Faults it found, fixed
  for both systems: `fwrite`/`fprintf`/`fputs` never reached files;
  `glUniform2f/3f`, `glVertexAttrib1f-4f`, `glTexParameterf` read the wrong
  registers; `glReadPixels` wrote 4 bytes per pixel in every format;
  `dlsym(RTLD_DEFAULT)` was refused; a crash at exit; missing `puts`,
  `getline`, `freopen` and others.
- **Mappings** also gained what the C++ version refused: private file
  mappings, `MAP_FIXED` inside a mapping, `mmap64`, `msync`. Changes to a
  shared mapping are no longer lost when it is made read-only before
  `munmap`, and files no longer grow to the mapped size.
- **`armr`** (`crates/armr-games`) replaces `linux/import-game.py` and
  `linux/start-game.sh`.
- **Checked on Linux:** six test programs, the Rust workspace tests, and the
  test game in a container (software GL) and on a Fedora desktop with a Radeon
  760M. **Checked for Windows:** Clippy for the MSVC target here; the build
  and gate in CI.
- **Not checked:** any commercial game, on either system.

## M2 first step: Linux runtime core builds and its host tests pass (2026-12-25 UTC)

**Status: in a second pull request, stacked on the M0 one; not merged.**
Branch `linux-runtime-port` from `rust-plan-v2-sound-linux`.

- **Host layer** `host_platform.h/.cpp` with Windows and POSIX sides; 27
  runtime files moved onto it with their Windows code unchanged behind
  `_WIN32`. Fixed an operator-precedence bug in the `clock_gettime` handler.
- **File system** `bionic_files.cpp` gains a POSIX side
  (`bionic_files_posix*.inc`) with the same containment checks and guest
  errors.
- **Build** `linux.cmake` and `xtask/linux_core.sh`; CI job `native-linux`.
- **Tests on Linux:** `ArmrAarch64Smoke`, `ArmrBionicFilesSmoke` (new, 37
  checks), `ArmrBionicWaitableTimerSmoke`, `ArmrHostPlatformSmoke` (new) all
  pass; the two new ones are clean under ASan and UBSan. Both new tests are
  also built and run by the Windows gate.
- **Graphics:** `native_gles.cpp` runs on the system EGL/GLES in an SDL2
  window (`native_gles_posix*.inc`, `host_window_sdl.cpp`);
  `ArmrNativeGlesSmoke` passes on Linux with Mesa under Xvfb.
- **Game host and scripts:** `ArmrCtrEntryProbe` builds on Linux;
  `linux/import-game.py` and `linux/start-game.sh`; the sound library is
  built next to the host. No game run on Linux yet (needs the owner's files).
- **Compile coverage:** 52 of the 65 original translation units compile on
  Linux (22 before). Remaining: the game-window shell, the Candy host, debug
  tools and the smokes that need Win32.
- **Owner to verify on Linux:** `xtask/linux_core.sh --provision` ends with
  `100% tests passed`; then import and start PvZ with the `linux/` scripts.

## Plan revision 2.0 and M0: real sound, frame pacing, Play services answers (2026-12-25 UTC)

**Status: in a pull request for the owner's review; not merged.** Branch
`rust-plan-v2-sound-linux` from `main` `7cbc53f`. The plan was rewritten (see
[RUST-MIGRATION-PLAN.md](RUST-MIGRATION-PLAN.md), section 1 for the review of
revision 1.1). From here on, changes land by pull request; the earlier
direct-to-main publication arrangement below no longer applies.

- **Sound:** new `crates/armr-audio-host` (Rust, cpal) plays OpenSL buffers
  through WASAPI on Windows and ALSA/PulseAudio/PipeWire on Linux;
  `native_opensles.cpp` uses it through `host_audio.cpp` and falls back to
  the previous timed discard when it is missing. 20 unit tests pass on Linux;
  Clippy clean on Linux and the Windows MSVC target; real ALSA output was
  captured and checked. Not yet heard on Windows with a game.
- **Speed:** `games/lib/frame.lua` sleeps only the rest of each 16 ms slot;
  `ISOMR_PRESENT_COST` measures the GDI present fallback.
- **Play services:** `games/lib/play-services-absent.compat` loaded as the
  lowest-priority compat layer.
- **Linux:** measured runtime port inventory in [LINUX-PORT.md](LINUX-PORT.md);
  one portability include fix.
- **CI:** `armr-pr-checks.yml` runs Rust checks on Linux and Windows and the
  full Windows runtime build with its zero-payload gate on pull requests.
- **Owner to verify:** milestone M1 steps in the plan.

## Publication authorization update (2026-12-25 UTC)

Owner explicitly approved regular updates to existing AH64-dll/armr main as well as rust-migration. Verified safe main publication: baseline 04f69c42 → C2 remote `1c3c20729fc5fa4cb42e83cb948cf22f3d01b72f` by ordinary non-forced fast-forward; GitHub REST reread verified both main and migration branch at that SHA and exact tree 177fe347…. Original C++ default and launcher unchanged. Future main advancement must check expected tip, preserve user edits, and publish only independently verified additive checkpoints; no unverified runtime default, force push, automatic release or unrelated edits. Historical C1/C2 entries below describe what was true at their checkpoint times.

## Checkpoint C1 — Rust component foundation (2026-12-25 UTC)

Status **IN_PROGRESS**, component tests only. Source integration SHA `556dfdf3b51b4da6dc2a777f0883f5669b6dba74`; lockfile commit `bba3563`. All six lanes have reviewed local worktrees. Original Windows C++ runtime files untouched.

| Task | Changes | Lead integration SHA(s) | Reviewer/evidence | State |
|---|---|---|---|---|
| A0 | Exact 158-baseline-file inventory, lawful synthetic ELF fixtures, CI manual workflow and native Windows baseline recipe | 4326630, 1b04a28, 556dfdf | QA independently generated baseline bytes and verified ELF differential; Windows baseline/runtime still not run | IN_PROGRESS |
| A1 | Rust 1.85.1 workspace, value/errors, checked guest ranges, safe ZIP/profile inspector and explicit diagnostic CLI, session lifecycle/cancel, versioned borrowed Dynarmic C ABI | 0a282e3, f038b3e, bba3563 | QA reviewed archive metadata, cancellation, escaped output; Linux strict Clippy/fmt and fixtures; C11/C++20 adapter objects compiled, no linked JIT call | IN_PROGRESS |
| A2 | Checked ELF and mapped guest memory, bounded dynamic linking/relocations, permissions, typed AArch64 call marshalling | 8ef057b, d8ed804, 432b58b, c5bae51 | Independent fixture differential: 24/24 preload maps, 307,200 bytes; 50/50 link/refusal outcomes (37 linked/13 refused), 475,136 relocated bytes, dependencies/exports/init sequence matched. No actual guest code run in C1. | IN_PROGRESS |
| A3 | Platform clock/Stop gates, FD and TLS service dispatch, private futex, mapped-memory preflight and stale-map writeback handling | 0d753f0, f416c7b, cf1c7f4, 810e4e8, d0d1d9e | Linux native clocks and controlled Rust guest-memory/FD/futex fixture tests; independent peer review; guest backend not wired | IN_PROGRESS |
| A4 | JNI descriptor/UTF/argument decoding and per-thread reference state | 7f85ecb | Independently release-built from exact lane commit: 11/11 fixtures; no guest JNI dispatch/JVM run | IN_PROGRESS |
| A5 | Bounded timed-discard audio contract, pointer/key queues, C/Rust EGL/GLES readback and swap adapter | 39c1c74, 94dab79, 165f60d, 2c929de | Independent real Mesa llvmpipe EGL pbuffer pixels, row order and stale/invalid context checks; physical video/audio and Window runtime not run; silent audio only | IN_PROGRESS |
| A6 | Full Rust application launch and both native platforms | — | NOT VERIFIED: no end-to-end Android execution, Windows native baseline/graphics, or physical Linux window/audio | BLOCKED ON INTEGRATION |
| B1–B7 | Feature expansion | — | No Stage B gate entered. | NOT STARTED |

**Integrated test result:** `cargo +1.85.1 fmt --all -- --check`, `cargo +1.85.1 test --offline --workspace --all-targets` (59 unit/integration cases across current 12 crates), `cargo +1.85.1 clippy --workspace --all-targets --offline -- -D warnings` succeeded on Linux x86-64. Diagnostic CLI `doctor` and `list-profiles games` ran on Linux; doctor explicitly reports no guest execution. Exact locked clean-release independent rerun requested. Native Windows CI recipe checked in; it is manual-only, no remote workflow was launched. No real APK, game assets, account credentials, external services or Google SDKs used. This checkpoint is not a build that can play games.

**Next:** integrate remaining independently reviewed lane changes; construct ARM64 synthetic JIT invocation from Rust-owned memory, module graph and imported services; run independent source/fixture comparisons. Add actual JNI guest table, app lifecycle/session/worker bridge and graphics contexts. Native Windows acceptance requires a suitable Windows environment/runtime.

## Checkpoint C2 — real bounded native guest execution (2026-12-25 UTC)

**Status:** A6 remains HOLD. Reviewed implementation frozen at `692502055017515a68c9be0ad7acf5ef7e2e0f60`; additional QA evidence-only commit `558c8b507516dfe262500b6b91797db772fb3a0e`. C1 remote checkpoint `c0c680641a5c24a2f911cd06f35f74339325a789` had identical source tree to local `bf74591`. No main changes.

* **A1/A2:** Real pinned Dynarmic source (`9d4582339990d4eae53f1dc7160686920fc2075c`) compiled on Linux; exact independently compiled C ABI wrapper library SHA256 `a7f5731026f97bc4448cc4ac5b06ea71cb3ef13337cf0169715dd352e9c0d29f`. Guest CPU uses Rust-owned checked maps, distinct execute/read/write permissions, finite translated-tick slices, typed register/stack arguments, return/SVC gates, cancellation and fault poisoning. Actual self-authored ELF ran eight arithmetic/store/reload cases; opt-in root CLI returned exact x0 and Stopped; unknown exports and absent trust flag rejected. Guarded stack, heap, module catalogue and ELF relocation controls passed.
* **A3:** Executed original ARM64 ELF with dynamic GOT import relocations into Rust bionic gettid, clock_gettime, owned-FD read, invalid-FD error and errno storage. Verified guest memory and return. Real Linux clock/file/futex behavior and 24/24 original C++ atexit trace comparisons passed. Current host API scope is partial; no full Android system services.
* **A4:** Actual guest JNIEnv table and trampolines ran slots 167/164/168/23 (NewStringUTF, lengths, DeleteLocalRef), UTF-16=4 / modified UTF-8=9 and zero remaining refs. Real exported guest JNI_OnLoad called JavaVM::GetEnv then JNIEnv::GetVersion, returned JNI 1.6 attached and -2 detached with restored SP. Separate desktop Java Probe oracle passed; this is not hosted ART or full Rust/JVM embedding. Lifecycle state and callback handling still must connect to actual APK runtime.
* **A5:** Real guest ARM64 ELF selected red/green lower and blue upper pixels through Rust GLES imported calls and actual Mesa llvmpipe EGL pbuffer swaps; invalid guest surface rejected without swap. Offscreen software GPU fixture only; legacy Windows fallback preserved; Windows visible window, Linux X11/Wayland visible session and physical graphics/audio not verified. Disposable Xvfb session could not open a local socket in cloud; no permission weakening attempted. Silent timed OpenSL worker now runs off UI thread; audible output still Stage B.
* **A0/QA:** 158 pinned baseline blobs inventoried; 24/24 pre-relocation load maps and 50/50 dynamic-link fixture outcomes (37 linked / 13 refused, 475,136 compared post-link bytes) remain matched. Original NativeActivity source fixtures and SDK/NDK build instructions exist; **neither APK built nor launched**. Build artifacts/game packages not committed.

**Independent exact results:** 90/90 default Linux Rust workspace checks, 98/98 opt-in native-feature checks (inclusive), 13/13 default CLI controls and 10/10 real opt-in main CLI cases (8 actual guest results, 2 explicit refusals). Clean archive rebuild and independent exact wrapper recompile; recorded hashes. fmt and Clippy -D warnings passed. Windows MSVC target **type-check only** passed with cross target std; no Windows native linker/runtime or actual game playback. The default C++ entrypoint is untouched.

**Next:** continue A2 multi-core/guest-memory correctness; A3 contained OS/libc services; A4 NativeActivity callback ABI, runtime linking and lawful package staging; A5 guest EGL activity lifecycle; A6 real fixture APK and visible window/audio-device acceptance, Windows user/CI test. Stage B speed/audio/Google frameworks and game compatibility not started because A6 is not met. All six active at checkpoint; no protected packages, real accounts, device integrity bypass or unsupported service impersonation.

## Checkpoint C3 — owned staged native activity, multi-worker and real imports (2026-12-25 UTC)

**Status: independent scoped publication APPROVED, A6 HOLD, Stage B not entered.** Exact implementation reviewed from clean local archive `f3bb33da6980143e61b3321e701e4d521686fac8`; evidence-only coverage update followed. Previous C2 remote both migration/main head `1c3c20729fc5fa4cb42e83cb948cf22f3d01b72f`, tree `177fe3477de406b81aae4741141cb54286c077a8`. Original Windows C++ default launcher/runtime remains intact.

- **A0/A1:** bounded binary Android AXML manifest decoder (UTF8/UTF16) and consented local APK staging; validated exact selected entries, CRC, compression and path/receipt controls. The first-party unsigned synthetic APK is constructed locally from source, not distributed or authenticated. Native activity root CLI executes only the exact owned ELF allowlist, refuses unknown/truncated/changed payloads, inconsistent receipts, path/symlink and manifest controls. No generic launch claim or security boundary.
- **A2:** independent real guest imported `dlopen/dlsym`, indirect call (57) and close; two distinct mapped DSOs run actual initialization/finalization in order. Rust memory supports guarded stack/heap, bounded private page mapping, validated relocation/linking and shared memory multi-vCPU global exclusives with serialized finite slices; not parallel-speed evidence or general loader/ART parity.
- **A3:** 118 named host/libc imports implemented in scoped Rust services, including actual virtual FD and clock operations, contained file grants, TLS and errno, private futex/condition/mutex/semaphore services, heap/mapping and asset/env primitives. Two genuine ARM64 worker routines used private futex wait/wake, distinct TLS and Stop/EINTR; full pthread creation/general libc still open. Frozen original C++ atexit traces matched 24/24. Native Windows locks/files unverified.
- **A4:** genuine `ANativeActivity_onCreate`, callbacks, touch, state save/restoration and destruction through staged exact native payload. CPU memory surface receipt: two creates, three posted frames, 192 pixel comparisons, two handled guest touch events, saved `AQ1!:01`, two destroys and no leaked guest allocations. This is not an Android installer, general APK, ART or desktop JVM.
- **A5:** same owned source EGL variant runs on real software Mesa pbuffer through actual guest EGL/GLES, with three swaps/768 pixel comparisons, input down/up, save/restore, no extra paused redraw, two destroys and no leaked allocations. No visible physical desktop/hardware result. Actual first-party guest OpenSL engine/mix/player uses 80 silent PCM frames at 8 kHz with completion callback, 10ms position, reset/stop/destroy and stale-handle rejection; still silent, no audible output.
- **A6:** exact final C3 independent clean archive Linux default **120/120**, opt-in native all-features **134/134** inclusive, no failures. Actual package binary-manifest/staging 29/29, root staged CPU activity 18/18 (two valid lifecycle runs plus sixteen negative controls). Frozen Dynarmic native library SHA256 `6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`. Strict Windows MSVC cross-target Clippy all-targets/all-features passes; **not** a native Windows link or run. Independent Linux OpenSL and pbuffer traces, and declared coverage matrix contain scoped evidence. Native Windows opt-in source/build recipe included; no job submitted.

**Remaining:** general/owned non-canary APK admission and launch, broad JNI/ART/Android/framework/profile parity, complete guest pthread/scheduler and dynamic linker compatibility, physical Linux GUI/Windows native and real hardware/audio, repeatable long-run and performance baseline. A6 and all Stage B gates therefore remain open; no real games, Google services, credentials or proprietary content used. Continue C4 reusable app/runtime ownership, guest JNI/linked module integration and native host shell without replacing the working default.

## Checkpoint C4 — reusable scoped guest runtime plus native media and worker lifecycle (2026-12-25 UTC)

**Status: independently approved scoped checkpoint; A6 HOLD, Stage B not entered.** Exact implementation archive `fcea83810f6ac6f26a9239e6424297c8761cf655` (C4 initial e79aaf9 plus isolated desktop host cfg correction). C3 previous verified remote main/rust-migration `f5b0f3df79b9015b6bb280bf6412338626346e67`, exact tree `e6053bc630ebd117c67b82c8bcf9b482d5677aa8` equals local df4a2c1. Both refs confirmed after ordinary non-force fast-forward; existing C++ implementation/default launcher unchanged.

- **A1:** Rust-owned direct-child CLI supervisor runs only the exact staged fixture command; bounded deadline, external host stop token and distinct abnormal/late exit. Real owned staged Activity child passed; timeout, missing stage, invalid trust and cancellation refusals. This is not a sandbox or whole process-tree containment, and Stop presently terminates this controlled child rather than guaranteeing guest cooperative teardown.
- **A2/A3:** Actual independently generated root/provider guest ELF reentrant dladdr/program-header callbacks (3 callbacks, early signed -3, result 73). Genuine guest pthread_create/join/detach/exit and thread-local destructors through shared machine; eight native scenarios including reciprocal join deadlock refusal, bounded detached guard stack and cancellation. Linux LP64 libc differential 2,286 integer-conversion cases. Not full pthread/library/OS parity or parallel-JIT performance.
- **A4:** NativeActivity now real guest JVM/JNIEnv tables with exported JNI_OnLoad, registered native method invocation (79) and unregister/stale rejection, 2 distinct root/dependency DSOs with real PLT transitions, activity callback/input/save/restore, and actual independently granted asset bytes. Fixed opt-in Linux desktop OpenJDK Probe process performs six genuine guest→JNI→Rust→Java calls with typed fixed method allowlist, identity, null/self, and unknown-method refusal. No ART/DEX/in-process JNI or arbitrary Java/Google services. Digest validation uses pinned optional RustCrypto sha2 rather than host subprocess; platform typecheck is not Windows runtime.
- **A5:** Genuine guest AArch64 shader/program/ES2 VBO triangle rendered through Mesa (480 exact non-edge pixels), sampled and partially updated padded RGBA guest-owned texture via stack parameter (512 exact pixels); out-of-bounds and stale-pointer/state controls refused. Owned staged EGL lifecycle retained three swaps/768 exact pixels, touch, save/restore and destroy with zero allocations. Native Linux X11/XWayland shell compiled/linked and correctly refused no display; Windows Win32 shell source compiled COFF and Rust MSVC type-checked, not native linked/run. Silent OpenSL still verified, no audible output.
- **QA:** Independent exact clean archive Linux **130/130 default**, **152/152 opt-in all-features** inclusive, zero failures. 33 package/binary AXML, 18 owned staged direct CPU, 6 owned supervised, 10 raw guest ELF and 13 metadata executable checks passed. Independent strict Linux and Windows MSVC cross-target all-features/all-targets Clippy -D warnings passed after isolated desktop cfg correction. Corrected exact archive live private Java Probe rerun passed. Native translator immutable SHA remains `6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`.

**Remaining:** broad ELF dynamic linking/TLS, Android runtime/framework and general app support, visible desktop/hardware and native Windows runtime, real audible audio, native-window long-run and comparative workload performance. A6 gate still held. No protected APKs/games, accounts or Google SDKs used; old C++ default remains. C5 work continues bounded linker reentry, libc/file support, explicit package assets, graphics procedure and indexed/uniform rendering, and local canary bundle preparation.

## Checkpoint C5 — owned assets, guest libc and richer graphics (2026-12-25 UTC)

**Status: independently approved scoped checkpoint; A6 HOLD and Stage B not entered.** Exact implementation `a37c94f0735a334aac15be580b9771196b07c5c1`, tree `5191b937988eb668ebe5f31870d1c3e9f8910958`, clean independent archive. Previous verified remote C4 both main/rust-migration `a9f50db3c52cef9e614a9c83bf4ca9cdb89c2346`, tree `5072039d5a5a6f8a3ed058590c0063675793fbf6` equals local 6adb19d, non-force C3 parent. Original C++ default launch/runtime untouched.

- **A0/A1:** Local opt-in Linux owned-canary bundle builder compiles pinned Rust and previously supplied trusted native translator offline, packages/stages only source-authored exact fixture, records hashes and refuses overwrite/invalid ELF/wrapper. Actual Start retried successfully; appended corruption to either native binary independently refused before launch; INCOMPLETE and symlink controls rejected. Output is a local test folder, not a signed release, security sandbox or general Android player. Doctor distinguishes optional compiled owned modes from unsupported generic execution.
- **A2:** Genuine guest self-reentrant `dlopen` through PLT and constructor, canonical handle, committed/pending visibility and error consumption, introspection and ordered discard, independent result 79. Explicit versioned ELF symbol needs/definitions resolve against the exact admitted provider, old/default versions produced 1131 both initial and dynamic path, mismatch and malformed metadata refused. Full dynamic TLS/general loader still open.
- **A3:** Checked process-private rwlocks, descriptor-backed real stdio stream operations, guest pthread_once preserving paused stack/registers. Actual two native guest-worker tests: initializer runs once with stack sentinels intact, failure resets control and a subsequent worker retries. Ten total scoped worker scenarios. No Windows native/runtime or general POSIX/Android library claim.
- **A4:** Exact separate staged owned asset canary verifies binary manifest, ELF, and two named immutable package assets before native entry. Genuine ARM64 onCreate reads 77 bytes including binary NUL and Arabic UTF-8, saves `ff b1 4d` and destroys cleanly. Root direct + supervised asset CLI independent 1 genuine, 16 before-entry mutation/link/missing/size refusals, 2 explicit trust/supervision controls. Actual guest JNI pinned readonly string and copied byte/int/long array element leases with 0/1/2 release modes, alias and pending-exception cleanup. Zero retained loans. Not arbitrary package assets, ART/DEX, Java framework or genuine service integration.
- **A5:** True guest GLES procedure resolver returns only registered immutable guest graphics thunks, unknown libc/service names null; no host executable pointers. Actual indexed draws with byte/u16 index ranges and mutations checked, real uniform transforms, driver state and bounded shader logs, genuine vendor/renderer with deliberately limited GL profile/extensions. Software Mesa independent triangle480/textured512/indexed480/uniform512 pixel controls. Scoped 89+ registered legacy GL name routes, not a game compatibility score. Physical window/GPU/audio still open; timed OpenSL remains silent.
- **QA:** Exact independent Linux **136/136 default**, **160/160 all-features** inclusive, strict Linux and MSVC cross-target all-feature/all-target Clippy passed. Actual root owned assets, earlier package/CPU/worker/ELF metadata controls, native two-DSO/JNI/string/array, reentrant/versioned fixtures and software renderer independently reproduced. Local bundle creation and Start, corruption and stale-marker controls independently pass. Immutable native wrapper SHA `6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`.

**Remaining:** mainstream APK compatibility and app-owned data/persistence beyond exact fixture; broad Android API/JVM/ART/DEX; guest loader TLS and full host ABI; physical Linux display/GPU/audio/input and native Windows clean run; full game and quantified long-run performance gates. No protected payload, external account or Google service used; Stage B not started. C6 continues scoped static TLS, cross-session map identity, activity constructor/finalizer ownership, true graphics region readback and matched owned subprocess timing. This is a source/fixture milestone, not an app release.

## Checkpoint C6 — static ELF TLS, process lifecycle and checked region readback (2026-12-25 UTC)

**Status: independently approved scoped checkpoint; A6 HOLD, Stage B not entered.** Exact clean implementation `a0ed316a9fdac0b31d360d0360c43f347b9091f3`, tree `92fcc5cff62e58523e3c3d997500ee5605783665`. Previous C5 public main/rust-migration head `fa673e89abd526fbc5c8fd6f04f9ee31f7723320` tree `98f81206f84eff25e6cfa02771285c73d81fc8b3` equals local ddbaada, non-force parent C4. Original C++ default remains untouched.

- **A0:** Independent timing protocol copies/hashes the distinct same-feature release binaries and pinned native wrapper, uses genuine owned receipts only, 2 warmups and 10 alternating samples per case. Initial equal-binary cache reuse was rejected and discarded. Two clean matched runs yield mixed medians and unstable tails under concurrent cloud workloads; no reliable speedup/regression or FPS conclusion. Raw independent and lead samples [here](coverage/measurements/README.md). The production performance gate is **not met**; a quiescent same-hardware matched baseline and physical frame/input data are needed.
- **A2/A3:** Real restricted initial-exec startup TLS (PT_TLS and TPREL64) of checked local/dependency ELF, initialized pointer/data and zero .tbss, alignment and malformed/overlap refusal; actual independent guest-created workers increment their own seed while parent remains unchanged and joined TLS maps retire. 11 real scoped worker scenarios. Checked heap map identity, atomic publication/removal of both guard pages, import SVC frame mapping bound once to the exact unchanged session and RX bytes. Cross-session alias/reused mapping refused. Dynamic TLS/TLSDESC, full loader and general pthread/JNI worker parity still incomplete.
- **A4:** Owned real two-module NativeActivity supports dependency-first 3 constructors, checked synthetic guest-only argv/envp, serial initial-exec TLS across ctor, JNI_OnLoad, actual activity/save, JNI_OnUnload, reverse 3 finalizers and zero live allocations. Explicit cancellation does not invoke additional guest cleanup. Terminal native host shutdown drains leaked string and array loans and Java references via allocation identity; late calls refused; ordinary Activity destroy preserves process-lifetime refs. No generic APK, ART/DEX, provider or service claim.
- **A5:** Genuine guest `glReadPixels` selected 3×2 region crossing differently colored texture rows, bounds/canary and alignment 8 plus preserved driver state. Real original staged EGL still 768 exact pixels, 3 swaps, touch/save/recreation and one clean process exit; failed or canceled path abandons guest rather than running teardown callbacks. Native Linux and Windows display/device proof remains absent.
- **QA:** Independent exact Linux **138/138 default**, **163/163 all-features** inclusive zero failures, strict Linux and MSVC cross all-features/all-targets Clippy. Previous CLI, direct/supervised owned and staged asset controls rerun; independent native static-TLS/guest-worker, process/JNI normal/cancel/shutdown and software Mesa region/display-fixture controls passed. Immutable native wrapper SHA `6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`.

**Remaining:** generic app admission and full native runtime/framework/ART/Java, physical window/input/hardware/audio + native Windows run, long-run performance and compatibility corpus. No protected payloads or credentials used. Continue bounded actual C7 staged multi-DSO package, loader/reentry, FBO and safe profile editing; no Stage B until A6.

## Checkpoint C7 — exact staged two-library app and offscreen framebuffer (2026-12-25 UTC)

**Status: independently approved scoped checkpoint, A6 HOLD, Stage B not entered.** Exact clean reviewed archive `096b169161172880481faa1278148d38b107312f`, tree `e0fbc43a41d80379c81264d4adb80c1270190883`. Previous verified main/rust-migration remote C6 `48c4ed9a36587192f4a637bd367ab64c4898c146`, tree `a1c9e1c5c7b3cb4cfec9af3d332894e2ac87a651` equals local 43ce60e; ordinary fast-forward and C++ default unchanged.

- **A1:** Actual root CLI now runs exact staged two-library canary directly or through fixed owned child supervisor. Copy-on-write legacy profile editor changes only allowed settings in a fresh ordinary .profile; preserves unknown metadata, effective last duplicate, Unicode and CRLF, original bytes and existing destination. Private Unix 0600 even under umask022, Windows trusted-parent ACL source checked only, no-clobber hard link or fail closed. 26 independent CLI controls incl two competing writers, one complete publication, no arbitrary profile script execution.
- **A2/A3:** Actual startup plus later dynamic loader namespace composes static TLS, pending owner-only symbol resolution, true per-thread TLS addresses/dlsym and phdr receipts, callback order with late TLS-free module referencing earlier provider initial-exec layout; new own-TLS module refused. Native four-ELF proof, 12 actual phdr callbacks. Scoped authorized regular-FD MAP_PRIVATE snapshot, 64 MiB cap, stable source object, no cursor mutation/shared/fixed/execute, and exact per-thread/storage AddressSpace identity preventing numeric cross-map alias. Original A2 26-file [source-grounded coverage](coverage/core-lane2.json), not blanket parity.
- **A4:** Original self-authored unsigned package with five CRC-verified entries: manifested root+helper DSO exact digest, two named immutable asset files; guest reads 77 bytes, dependency TLS, 3 real constructors, JNI load, saved `04 ff b1 4d`, normal destroy/JNI unload/3 reverse finalizers, explicit canceled second process verifies no guest cleanup. Root actual route independently 1 genuine+29 pre-entry tamper/missing/link/receipt controls+2 trust/supervised. This is exact canary admission, not APK authentication/general execution. A4 [named JNI coverage](../../crates/armr-jni/coverage/README.md) identifies 121 legacy slots, 34 scoped implemented, 11 partial, 76 not dispatched; 40 individually exercised in genuine guest fixtures. No ART/DEX/general Android.
- **A5:** Genuine guest shader renders actual texture attachment and samples into default framebuffer, changes attachment size/bounds, deferred texture retirement, failed/retried blit, incomplete/stale cases; bounded depth/stencil renderbuffer and true fragment comparisons. Four Mesa pbuffer swaps/1,024 exact pixels, earlier region/readback/texture/index/uniform and staged EGL768/clean exit still pass. 105/241 named legacy GLES routes scoped, not a compatibility percent. No physical window/GPU/audio/game.
- **QA:** Exact independent Linux **144/144 default**, **169/169 all-features** inclusive, strict host and cross-MSVC all-feature/all-target lint. Package33, CPU18, supervisor6, profile26, metadata13, bare ELF10, staged assets 1/16/2 and graph 1/29/2; genuine guest static TLS/loader/graphics and clean staged retests passed. Immutable native wrapper SHA `6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`.

**Remaining:** generic app admission with actual OS-backed isolation and permissions, general native/JNI/Android framework/ART and compatibility profiles, actual Windows/native physical Linux window and audio, matched physical performance and long-run. Existing C++ working build remains; no protected APK/game, credentials, external Google provider or integrity bypass. C8 continues scoped real callbacks, truthful properties, texture formats/mips, compatibility inspection and loader integration.

## Checkpoint C8 — unified owned namespace, native callbacks, host input and texture scope (2026-12-25 UTC)

**Status: independently approved scoped checkpoint, A6 HOLD, Stage B not entered.** Exact clean reviewed archive `7b0b37b64c129adb93894d7b9e3e96d3aa23567c`, tree `f94ca6106284917fcc9206d6127cae38afefb44d`. C7 public both refs initially `991d408bd47a95d77e15782ffa5eb739427a5093`, tree `a4676ed2451964cbe1b03fb63e2f893db4b79397` equals local 71fd490; C++ default unchanged. Authorized standard public GitHub Windows native CI is a separate temporary migration-branch-only checkout of this exact C7 source; main remains reviewed additive only. CI run does not imply native physical GPU/audio/window.

**Native Windows hosted check:** [run 51795011572](https://github.com/AH64-dll/armr/actions/runs/51795011572), job 160124897064, temporary CI-only commit `c220ec6af98097949e2b560b1007b7ac3d07f9c0`, C7 source ancestor above. Standard public `windows-2022` runner, read-only contents, no secrets or paid runner. Checkout/source guard passed; native MSVC synthetic job in progress at ledger write. Initial run 51794840901 had invalid YAML guard and zero jobs; corrected syntax once before successful runner start. Temporary workflow deleted first (cc52fa6), then marker deleted (b2dd1e086c51f918cf0779c50068819de6334f0b); exact original C7 tree restored on migration, both cleanup commits verified zero runs. Main remained C7. No native test success claimed until job result.

- **A1:** Bounded structural legacy compatibility report only: original CTR 9 exact rules, PvZ 59=40 exact+19 wildcard (one historical interior wildcard ambiguous), 20 independent actual CLI controls. No application of hardcoded host, identity, account, service, permission or Android/Java values. Actual read-only host preflight and [general admission ADR](ADR-004-GENERAL-GUEST-ADMISSION.md) record absence of physical display/GPU/audio and a benign unshare-all sandbox test refusing with NETLINK_ROUTE operation not permitted, no bypass; keep arbitrary APK admission disabled.
- **A2/A4:** Genuine unified four-ELF NativeActivity/JNI startup and late loader namespace: real initial TLS/2 startup constructors, late DSO constructor plus nested phdr3/dladdr/dlsym and callback in dynamic module calls actual guest JNIEnv. Saved/restore LDR:47:8:2, reverse 3 finalizers, zero live guest allocations, cancellation and unadmitted library refusal. Owner-visible exact mapped callback provenance, no arbitrary dynamic path. Actual guest registers/executes all 16 NativeActivity NDK callbacks with mask ffff and checked content rectangles. Guest `ANativeActivity_finish` coalesced safe-point drain, stale instance/duplicate refusal. Generic ART/DEX/Android framework/worker JNI not complete.
- **A3:** Real Linux UTC/local calendar APIs, checked LP64 56-byte tm and cleanup of pinned separate thread storage; 1,200 UTC plus 1,200 dirty normalization comparisons, UTC and New York local roundtrips and actual guest worker pin cleanup. True limited ARM64/ARMR product properties only; unknown unsupported security/device/GMS fields not fabricated. Windows source/cross lint only.
- **A5:** Actual guest ES2 texture formats RGB/RGBA/A/L/LA and packed formats, checked mip levels/charge and real generated minification, 1,024 exact software Mesa pixels; actual mixed guest key/motion with timestamp ordering, repeats and focus-loss canceled release. Optional X11/XWayland/Win32 shell routes focused owned-window keys and finish safely, source Linux and COFF/Windows cross check only, not physical display/keyboard. Previous staged EGL768 and real offscreen draw controls pass.
- **QA:** Exact independent Linux **154/154 default**, **180/180 all-feature** inclusive, strict Linux and MSVC cross all-target/all-feature lint; package33, supervisor6, CPU-stage18, profile26, compat20, metadata13, bare native10, asset1/16/2 and graph1/29/2. Independently rebuilt namespace four ELFs and native guest lifecycle/constructor/late callback/cleanup, all16 callback/async finish/calendar/mips/key and staged EGL768. Immutable native wrapper SHA `6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`.

**Remaining:** not just physical test evidence: generic app admission/OS-backed isolation, broad Android framework/JNI/ART/DEX/legacy Lua, ELF and native libc/GL breadth, genuine guest-worker JavaVM attachment, physical window/input/audio/GPU, native Windows and matched long-run/game performance. No protected APK, account, GMS or integrity bypass. Continue C9 actual nested fresh TLS-free graph and guest JNI/worker paths plus state/format parity, keep C++ default and exact canaries.

## Checkpoint C9 — guest JNI workers, nested ELF, and actual Windows linker correction (2026-12-25 UTC)

**Status: independently approved scoped Linux source checkpoint; A6 HOLD, Stage B not entered.** Exact clean reviewed implementation `f1647d7513c79c85ec225cb85a7cdeae3aee8f59`, tree `e10bc717e5c31744e1a287ac327d05d110e35bd4`. Previous C8 verified remote main/rust-migration `5332b6fdfc183559e7f678d69af91227c668bebb`, tree `ba6681b11299816947a2aa784ee7481ec074677d` equals local 1eca2a0; C++ default unchanged. C9 initially published on migration only while the native retry ran; corrected additive C9.1 below is approved for both refs.

- **A0/A1:** All **158 original baseline blobs** dispositioned with exact path/blob/owner in [source-disposition.json](coverage/source-disposition.json): 81 scoped partial counterparts, 41 retained unported/unverified, 34 reference/oracle/docs and 2 retained external dependencies. These categories are not progress or compatibility percentages, and no broad parity is claimed. Actual no-execution private stage classification 49 independent controls (10 scoped positives, 39 refusals) selects exact CPU/EGL, asset and two-module graph admission recipes; CPU/EGL checks known ELF and manifest selection, not unused assets. No signer/general eligibility or guest execution.
- **A2:** Real owner-only nested fresh TLS-free library graph inside startup/later constructor, 7 genuine callbacks, result79, correct 2/3 constructors and 1 retained handle; actual fault after 7 calls quarantines/rolls back both child and parent, original committed graph remains, no mappings/handle leak. Exact named Android libc version/provider grants link five actual host imports and seal grants for entire namespace; genuine native guest 11 Rust Bionic calls/result81, dynamic ctor/fini and all allocations returned, absent/wrong version/provider refuses before mapping. No name-only fallback or general late TLS/ELF compatibility.
- **A3:** Checked guest-only signal mask/action/altstack and worker inheritance, deliberate refusal of nonzero signal delivery, stale target MappingKey refused. Original C++ signal oracle 457 exact matched rows and 8 deliberate correction checks. Scheduler opt-in hook verifies trusted worker thread identity, paused RX SVC/stack/TP and map, retires hook before TLS cleanup, refuses failed cleanup/fault. Independent actual worker JavaVM fixture exercised through this hook.
- **A4:** Genuine typed guest GetJavaVM/GetEnv, checked throw/clear/rethrow exact Throwable identity, null/ancestry. Separate owned multi-worker native JNI_OnLoad uses two actual guest pthread_create/join, initially detached, wrong version refusal, attach/reattach/detach and implicit exit cleanup, fresh env, shared global and thread exception isolation; all VM owners/refs retired. Not yet same shared NativeActivity/media driver, full JavaVM/ART/DEX/Android framework. Current named JNI ledger 36 scoped, 13 partial, 72 absent; 45 named actual guest fixture slots, no application compatibility score.
- **A5:** Native normalized SHORT/byte/fixed/float guest VBO components, constant/scalar/vector attributes, actual driver program/precision/active uniform/attribute reflection and real uniform matrix/array-element reads, bounded strings/canaries/object lifetimes. New two Mesa 512 exact pixel controls, prior mips/framebuffer/state/staged EGL768 pass. Named GLES routes now 136/241 scoped; physical GPU/window/audio/game and broad extension support remain unverified.
- **Actual native Windows result:** initial authorized standard runner [51795011572 job](https://github.com/AH64-dll/armr/actions/runs/51795011572/job/160124897064), exact C7 source guard and pinned Dynarmic MSVC DLL/import-lib compile succeeded; actual Rust native test link failed LNK2019 unresolved QueryUnbiasedInterruptTimePrecise/QueryInterruptTimePrecise, then LNK1120. No tests executed. Cross-Clippy could not detect this. Independently reviewed isolated correction `88967f06c75b0ebb653cd173198b7e66a1d1c7f1` splits exactly these two unchanged system API signatures to the documented Mincore.lib import ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/realtimeapiset/nf-realtimeapiset-queryinterrupttimeprecise)), adds Windows-native clock domain test; Linux5 and MSVC source checks pass, **native result from retry recorded in C9.1 below.** One free standard hosted retry executed; temporary workflow only migration branch, no secrets or paid runners.
- **QA:** Independent exact Linux **160/160 default**, **189/189 all-features** inclusive, strict Linux and MSVC cross all-target/all-feature lint; all previous package/CPU/asset/graph/supervisor/profile/compat/metadata/bare native CLI and 49 classifier controls. Actual rebuilt nested/versioned worker-JNI/Throwable signal oracle and software Mesa state/reflection and earlier staged controls pass. Immutable native wrapper SHA `6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`.

**Remaining:** substantial original unported/partial JNI/framework/ART/DEX, libc/GL/title/legacy script, full launcher/app isolation plus physical devices, audio, native Windows acceptance and meaningful long-run/game performance. No arbitrary APK, protected game, GMS account, security/integrity spoof or Stage B. C10 continues real worker+Activity unified session, ELF RELRO and contained directory operations, EGL actual sample resolve.

## Checkpoint C9.1 — native Windows partial execution and test-only newline correction (2026-12-25 UTC)

**Status: reviewed additive source correction approved for main and migration; native Windows full gate still HOLD.** Actual second public standard Windows runner [51796903967 job 160130900657](https://github.com/AH64-dll/armr/actions/runs/51796903967/job/160130900657), exact C9 remote implementation `af98be924e96cd9f05f92cdb90acfc74202e3e8a`; CI-only head `49f7472f785c662348d746e5e4b1019b2b7d7c4a`. Native MSVC pinned Dynarmic library and Rust link succeeded, proving the actual Mincore import correction. **178 tests passed, 1 failed among 179 reached**, not the entire suite. Genuine guest ELF clock/TLS/FD, CPU math/memory, pthread lifecycle/worker TLS, calendar cleanup, cancellation and signal metadata passed. The profile-edit test failed because Git's Windows CRLF checkout meant the test's LF-to-CRLF transformation doubled carriage returns. Subsequent platform clock-domain/session and release CLI checks were not reached.

- Isolated test-only `b7520a33d4df6c238232fb8fe293e51d4653728e` normalizes existing CRLF to LF, then constructs the intended CRLF input; explicitly checks no double CR, preserves the original expectations and production parser. Independent fresh LF and deliberate CRLF archives each passed all 12 package tests; independent audit of remaining Windows platform/session/types/CLI controls found no additional concrete checkout assumptions. Full real CRLF Git checkout with native Linux wrapper also passed **189/189** all-feature tests and actual release CLI 13 metadata, 10 guest/refusal, 33 binary AXML/staging checks. This is Linux evidence, not the third Windows result.
- The second CI trigger and its marker were removed sequentially without retriggering; verified migration cleanup `c9b5de4d8662e3a0acaf4c324fd0d77cd0891b1b` has original C9 tree `780e3a55ba0be9dad82bbfd50cc1e4535798256a`; main remained C8 during that run. User authorization permits normal, reviewed additive main advancement with original C++ default intact. **One further** standard-free native Windows retry approved for this corrected exact source after independent audit; temporary narrow migration-only trigger, contents read, no secrets/paid runner. No fourth attempt without a new decision.
- A6 still held: no general APK safety, arbitrary game, physical Windows/Linux display/GPU/audio, Google service, or speedup claim. C++ default remains unchanged.

## C9.1 actual native Windows success (2026-12-25 UTC)

**PASS for scoped native Windows synthetic tests**, exact reviewed source `1adbad010de3bdea9ae82abc1af77b2130442cb0`, [job 160135575418](https://github.com/AH64-dll/armr/actions/runs/51798375080/job/160135575418). Actual standard hosted Windows runner verified CI-only commit `56ba41d8587bc7191e923efca335a85f97ee73f3` and exact reviewed parent, pinned native MSVC Dynarmic built, all **188 tests passed, zero failed/ignored** across 59 result groups. Actual precise clock domain test passed, along with CLI13 metadata, 10 real ARM guest/refusal, 33 binary manifest/staging controls. Native DLL SHA256 `a388f56313a7c7ccb284f67f310f8d65ba53cd91ffb4934142ea76d8b88c3aaa`, import lib `5dc5d3e7f1c24cdb2c9ac6c514ba958a06638bb0396ef0c7425df609c9ffa8d0`. Owned staged NativeActivity explicitly **NOT RUN**, no supplied original ELF. Physical Windows GUI/GPU/audio/game, arbitrary APK/Google and A6 not met. Temporary workflow/marker removed via non-force commits `c767dfe614ea2616373a4ad6d5620ce7ed06eab4` and `33a07b8e1a5b17b87f65c29205ebaeea13dc246f`; both generated zero jobs; latter tree exactly C9.1. Third authorized run complete; no further retry.

## Checkpoint C10 — shared guest Activity/worker, checked RELRO, directory and EGL controls (2026-12-25 UTC)

**Status: independently approved scoped Linux source checkpoint; A6 HOLD, Stage B not entered.** Exact independently tested implementation `4e53cbab603bf214f3a52e5b20b362728ee7ce7d` tree `3e2018f4541bf58d9ab6a7ad13d58bea74626734`; source-only Git bundle restored byte-for-byte after cloud reset (verified exact tree and source history). This merge preserves C9.1 independent CRLF test correction and approved ledger. Native Windows success above is C9.1 only, not C10. C++ default unchanged.

- A1/A4 actual source-owned NativeActivity + shared guest pthread JNI path in same machine: 3 sessions/3 attaches, 2 explicit/1 implicit detach, zero remaining owners/refs, saved WA1→WA2, zero guest calls after live cancellation. Actual direct & supervised root staged path; 14 pre-entry refusals. Classifier 60 controls, 13 scoped/47 refused over five fixture categories. No general APK eligibility or OS sandbox.
- A2 actual compiled ARM64 RELRO with RELATIVE/GLOB_DAT, relocated readonly pointer, adjacent RW value4→7, real guest STR to readonly original address faults and pointer unchanged. Malformed RELRO/exec stack/text relocation refused; prior namespace/loader/JNI regressions pass.
- A3 retained handle-contained file/directory metadata, mutations and checked guest DIR/readdir/close; independent 766 real Linux directory controls plus guest 7 real SVC calls mkdir/opendir/readdir×4/closedir. Refuses traversal/links/cross-mount/read-only; adjacent sentinel unchanged. Native Windows directory implementation cross-check only, not executed.
- A5 27 scoped EGL names, actual 4x config and EGL/GL sample-count agreement, real waits/interval/query/guest pbuffer. Mesa 4x readback/present explicitly refused (direct driver nominal-success blit returned incorrect black pixels); no fake result or downgrade. Explicit separate zero-sample render 512 exact software pixels plus 3×2 pbuffer and prior staged EGL768 clean process teardown. Hardware MSAA not verified.
- Independent actual Linux **167/167 default, 197/197 all-feature** inclusive, strict Linux/MSVC cross Clippy, all earlier root routes plus worker1+14+2, classifier60, directory766 and signal457+8, real RELRO, native namespace/JNI and Mesa regressions. Exact source-only checkpoint was durably saved before cloud reset; later C11–C13 local-only refs were lost, require reconstruction with fresh evidence, not claimed as published. Remaining partial/no Android ART/DEX/framework, libc/GL breadth, unified host routing, actual OS isolation/physical devices, audible sound, comparative game performance and Google services.

## C11R-core — recovered and newly verified scoped ELF/memory/diagnostics work (2026-12-25 UTC)

**Status: scoped Linux source checkpoint; no Stage A gate promotion.** Local exact code+QA+owned benign diagnostic `557faa02b2307e4bd8f600b2e7684019bc5a7340` tree `67d25efdcba05cfaca4b7e54f2f49b361dffad68`. Prior C10 both public refs `35f7fb635b74cfe981e5758c9a6609d2d62c73e0` tree `a8bb2eb55c7a043ef321d13bb7c8c546547a6be2` equals local recovery base `7351eba`. Lost local prior C11–C13 exact source reconstructed, not claimed as original commits; newly verified core d612d7716886d3eeaa70c5bde8029d17fb2f2cda and evidence fe704e39064f1f984cdf7a639e9cd3d7e310858c. Actual restored C10 197/197 native Linux tests repeated with rebuilt bridge exactly SHA `6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`.

- Real linker-emitted Android APS2, standard RELR, Android RELR and RELA controls each return1165 on genuine translated ARM64; independent baseline differential 9 matching decisions/metadata/byte images, one known standard RELR correction (frozen C++ failed to rebase five target pointers; independent decoder verifies every corrected value and unchanged other bytes). No generic link fallback. Strict executable origin receipts reject tainted RX→RW→RX storage, stale code and executable reauthorization by pending batch.
- Real SysV/GNU/dual-hash fixtures each execute result842, 25 malformed table controls refused and valid empty-export controls. Independent historical fake-bloom fixture previously accepted by C++ now correctly rejected, separately corrected metadata matches; 37 linked/14 refused, 475136 matched bytes, one deliberate refusal, zero unexpected differences. Manual workflow uses explicit strict oracle option rather than label the historical malformed input success.
- Non-executing diagnostic uses real checked relocation walker and scoped exact import/provider/version metadata, reports missing host services without invented callable pointers. Actual supplied owned graph and exact host grant controls, prior native TLS, phdr, RELRO, nested reentrant and actual host version result81/11 calls rerun. Original C++ launch remains default; not unrestricted APK support.
- Full integrated actual Linux native locked workspace **202/202**, strict Linux and Windows MSVC cross-target Clippy passed. Native Windows C9.1 PASS remains scoped to that exact checkpoint, not these new source changes. Benign Linux isolation diagnostic compiled only; does not verify enforcement; no cloud sandbox fallback or retry. A6 HOLD.

## C11R-runtime — reconstructed typed math, JNI arrays and real looper/texture/VAO scope (2026-12-25 UTC)

**Status: independently approved scoped Linux checkpoint, A6 HOLD.** Exact integrated source `b0e05f10d726fdd9e469307f898ce950ba245850`, tree `d67da3caa2a8cbb1cb60f64f7563d2e09741dafc`, clean independent native/full archive. Previous reviewed core public both refs `cb8aea7bf60b0303ca1eb7c2577f3c150f1e2e06`, tree `1164ce47e3f121b4308df55aa761488487d46dfc` equals local21de17e. The historic source was reset; these are new restored/retested source revisions, not claims of recovered original commit IDs. Earlier real C9.1 native Windows pass remains exact to C9.1, not this source.

- **A3:** Restored checked typed 52 libm/difftime/drand48 names, actual paused register vector/scalar output and exact guest pointer preflight. Fresh independent 2785 Linux LP64 math oracle comparisons, zero differences (NaN class, not payload); actual native ARM64 math fixture, existing shared/worker tests. Default guest FPCR only, FPSR unchanged; broader fenv/varargs still not claimed in this checkpoint.
- **A4:** Scoped JNI reference array slots172–174 + GetArrayLength; stable leaf identity, null and aliases across guest threads, strict slot/text caps (8MiB actual retained UTF16 string/Throwable backing). Independent actual ARM guest serial OA5 and guest pthread OA7, four typed exceptions, cycle refused, all refs/workers retired; two rebuilt ELF pins c76d6fe6… / 9649a311… verified. Named JNI ledger36 scoped/16 partial/69 absent, 50 individually guest-called. No full ART/DEX framework.
- **A5:** Actual looper readiness, wake, bounded poll/timeout, disjoint optional outputs preflighted; honest sensorless device metadata and owned-window query/refcount. Real AArch64 mixed motion/key/looper9. Actual native Mesa default/FBO copy and ETC1 selected compressed upload1024 software pixels; actual scoped VAO state, retained inactive deleted buffer mirrors and 512 exact pixels. Named baseline GL149/241, EGL27/27 scoped; ANativeWindow 7 routed/2 ENOSYS/1 missing, ALooper6 and limited sensor names15. No blanket extensions, all ES3, hardware/MSAA/visible/input/audible or gameplay claim.
- **QA:** exact independent **177/177 default, 212/212 actual native Linux** tests, zero failures; strict Linux and Windows MSVC cross-target all-feature/all-target lint. Actual prior stage CPU18/worker1+14+2/graph1+29+2/assets1+16+2, classifier60, metadata13/bare10/package33/supervisor6/profile26/compat20; rebuilt all original five stage ELF/helper pins. Native staged EGL768/three swaps/two recreates/save AQ1!01/zero allocations/healthy shutdown; full media regressions and actual shared JNI arrays. Initial looper adapter borrow-lifetime compile failure was isolated and corrected before actual pass. No generic app, real device, A6 or Stage B.

## C12R-app — one explicit owned stage selector and actual Java→NDK asset capability (2026-12-25 UTC)

**Status: independently approved scoped Linux source checkpoint; A6 HOLD.** Exact source `c9302a91aa7cbf0df94324c3d94c1d1a20ead5d8`, tree `679acf274224e8a0bce39485b997a6ba1eb5265f`; merge `6a512fb76245c4b3744f660d1f3572a9b6e0101a` changes only previous reviewed ledger/disposition/coverage. Previous public main/migration `83039ceb480dfd0671aed82da2df180efb143151`, exact tree `0d1baae17ad85775a470675e2ab455250d7340ca` equals local055dc62, C++ launcher unchanged.

- One explicit `run-owned-stage --trusted-owned-fixture` / `launch-owned-stage --trusted-owned-fixture` headless selector chooses from six exact original stage kinds, never wildcard APK/unknown files. Existing specific routes remain compatible. The chosen fixture repeats its own exact admission on entry; EGL classification is recognized but headless selector deliberately refuses, no CPU substitution. Actual read-only classifier 72 controls (15 scope positives/57 explicit refusals), 10 genuine direct+supervised executions across five headless stage kinds and 33 explicit refusals, original bytes unchanged. Without optional supervisor/worker build features, actual selector explicitly refuses those routes.
- Real serial ARM64 Activity obtains inherited `getAssets` via GetMethodID and CallObjectMethod direct/A/V, live object/receiver/env provenance; actual NDK AAssetManager_fromJava returns the same owned native manager, two original staged assets read (77 bytes), guest save `ff b1 4d`, wrong/stale capabilities refused6, refs_after0. Original ELF `9da03ffa800e4ef7bea17f6c008b43fb5aecdaf4d8109e061382d026cea0fbde` and unsigned local synthetic package `c37efa6b00c71a1b7e57b4ffd25845a91e401ee918ebf7a4531f32428a7a9851` rebuilt byte-for-byte after reset. Actual root stable receipt/24 pre-entry controls plus two trust/supervised checks independently pass. No general Java framework, Play services or ART/DEX claim.
- Independent clean exact Linux **177/177 default, 212/212 actual native** all-feature tests, strict Linux + MSVC cross Clippy pass. Actual six owned source-build/stage paths and unified selector as above, metadata13. Real C9.1 Windows success is still exact earlier code only. Physical display/audio/GPU/input, actual general app isolation, broad Android services and matched performance remain open.

## C14R — genuine shared guest Activity, JNI worker, owned file/assets, typed math and real graphics in one session (2026-12-25 UTC)

**Status: independently approved scoped Linux source checkpoint; A6 HOLD; Stage B not entered.** Exact runtime `82fb108b5a783b3064f108e4bac924244086a0e6`, tree `de38753f7bf62b78069c11e52fe084c5c0b378d4`; docs and optional seventh owner matrix source followups only. Previous public main/migration `b16a445a90a97d4ae132f86e4a91f02b1bce82db`, tree `9392544b395269986e271196a9a36eaf402b9bba` equals local4acb311, original C++ default untouched. Actual earlier native Windows C9.1 passed188/188; no native Windows execution of this new candidate.

- **Actual combined shared runtime:** original source SHA `cfee86255d04de02a327c06727f7d1ef8b5f414c88106225e09c23be338850dd`, ELF SHA `8e1dc72f6707e40b874edf26942169ab55ba27fe1ae7fc2187f8f116ce84fb16` rebuilt byte-identically. Genuine translated ARM64 NativeActivity starts attached JNI pthread, actual immutable asset read and preopened read-only virtual FD, rejects absent sibling, actual typed pow and join; same session owner executes real instanced GLSL/EGL software frames with exact **512 pixels**, actual input down/up changes phase, saves, tears down and JNI_OnUnload retires scope. Independent deliberate worker-media request admitted/attached then fails at primary-only gate, implicitly detaches, zero actual backend calls/swaps/active roots. No pasted image, host-generated substitute guest or false GL success. Single owner graphics; no physical window/GPU/audio/game or installed APK. Same-session audible or silent OpenSL dispatch and generic package admission still separate.
- **A3/A2:** Six actual scoped direct/va-list ARM64 format buffer operations, checked GPR/V/stack decode and atomic guest writes/cursor, compiled original 7 integer/9 FP stack-spill control passed; independent 2126 exact comparisons plus16 atomic refusals and2 explicitly documented alternate %G host-boundary differences, no unexpected. Actual Clang global strong stack protector fixture protected native return833, TP guard same, readonly guest write fault, original compiler detects owned synthetic corruption and both shared processors stop; no stack-protector bypass or compiler TLS claim. Every genuine worker frame now verifies exact attached TP mapping and guarded SP including negative real scalar guest control. Full independent A3 combined75/76 tests and fresh exact selected probes. Broad printf sinks, locale/FPCR and full libc still open.
- **A4:** Real source-owned staged Java InputStream direct/A/V reads/skips/available/close through the same 77 immutable assets; saved `0e 3f a5`, four live typed/provenance refusals, refs0, exact staged ELF `77e7ebdb4…` / APK `19849434…` and24 pre-entry +2 root controls. Unified owned-stage classifier now seven exact kinds, 84 checks (17 valid scopes/67 refusals); actual six headless kind direct/supervised12 and38 refusals, no input bytes changed. EGL still requires optional backend. JNI ledger36 scoped/26 partial/59 absent, 60 individually guest-called; no generic Java/ART/DEX or GMS.
- **A5:** Actual native core/ANGLE-shaped instanced arrays/elements and divisor per-VAO, bounds vertex versus instance separately, fifth/out-of-range and excessive product rejected, 512 exact software pixels; all previous offscreen and staged EGL768 healthy tear-down. Named GL152/241 scoped, 89 missing; remaining groups in [PARITY](../../native/angle-ffi/PARITY.md). No full GLES3, WSI, physical MSAA/audio/device or FPS claim.
- **QA and owner workflow:** clean exact independent Linux **183/183 default, 227/227 native all-feature**, zero failures, strict Linux & Windows MSVC cross all-target lint. Actual combined shared process and all seven prior original stage fixtures independently rebuilt; optional seven-stage [offline owner matrix](coverage/owned-linux-matrix.md) actually completed42/42 steps with scoped results, proof of failure/INCOMPLETE behavior and no software downloads. Original 158 blobs disposition:85 scoped partial,37 retained unported/unverified,34 reference/oracle,2 external; not code parity percentage.

A6 remains held. Main-owned transactional late module namespace with committed-only shared callback authority, broader scoped file/runtime/JNI, same-session audio, real OS isolation and physical target testing still outstanding. C15 foundation is isolated and genuine worker callback after loader commit tested; do not declare general Android compatibility or performance improvement before actual gates.

## Checkpoint protocol
Only lead advances remote rust-migration and verified authorized main checkpoints, with no force push. Check previous main head and preserve user edits; never publish WIP defaults. Record UTC, task ID, lane, exact parent/base/change SHA, coverage delta, actual checks/platform, reviewer and blockers; preserve last verified SHA. A commit cannot contain its own hash: its file history identifies the ledger checkpoint. See full plan for criteria and resume workflow.


### EI.19 — Windows preparation handle and DEX high-register moves (source checkpoint)

Hosted run #76 verified both variants of the same owned Android Activity through
prepare/import, its actual onCreate log and completed lifecycle on Ubuntu.
Its AAudio pump test also confirmed one completion per error callback, with the
correct delivery outcome; this is not a speaker-quality test. The Windows Rust
job reached the *same* new test but could not reopen games/app.profile:
Windows error 32. The profile writer is now closed after sync, before the
importer reopens it with FILE_SHARE_READ. The same Windows test remains required.
No sharing flag, synchronization, verification, or test was removed.

Implemented six DEX 22x/32x move variants for scalar, object and paired-long
registers. Bounds are checked on preparation and again when executed; the
32x reserved high byte and reference/scalar categories remain checked. Existing
execution, multi-DEX and call budgets are unchanged. Added category, high-frame
and overlapping-wide checks. Managed APK resource discovery now recognizes the
same EditText.setText(int) overload already accepted by the interpreter.
These source changes have not yet passed the next hosted gate. They do not add
the mixed Java/native loader, prove a publisher game runs, or deliver Google
Play services.

### EI.20: ordinary presentation, mixed-host fixes, measured Linux baseline

- Hosted EI.18: Linux Rust passed. Linux native built and its explicit profile displayed the owned Signal Garden; its ordinary automatically prepared route selected a worker despite the absence of any application EGL swap and failed. Windows Rust reported sharing violation 32 while reopening its own newly written profile. EI.19 closes the writer before reopening. This checkpoint conservatively chooses owner presentation for a single fully inspected GLES-drawing/non-presenting library. App-managed EGL and uncertain/deferred imports retain worker routing; explicit choices remain available. No per-title lookup.
- A third generated Android Activity explicitly exercises high scalar, object and wide move forms: the prior release refused it at opcode 0x08. Ordinary import and execution on both hosts are CI gates, not yet claimed passed at this commit.
- Same real ARM64 Waving Cubes scene, same EI.18 Linux binary and software renderer, four counterbalanced paired launches after warmup: 21.5 vs 36.5 median rendered frames per 8-second budget (checked vs existing direct-eligible mode), won 4/4; median first swap 729 vs 548 ms. [Per-run evidence and conditions](measurements/linux-waving-cubes-EI18-memory-paired.json). Not a new optimization, commercial-game FPS or GPU hardware result.
- Implemented per-launch caching of a managed helper's validated instruction layout on real DEX execution. Each immutable linked method is validated on first execution; errors are not cached. A separate release-mode paired check times 128 helper calls with and without caching on identical inputs and checks their result. Until it runs, no speedup is claimed for this change.
- The [general APK checklist](GENERAL-APK-ACCEPTANCE.md) now distinguishes a Wine rehearsal of the exact Windows archive from CI on Windows, physical hardware and speaker testing. No Wine result yet. Ordinary managed/native loading, game upgrades and legitimate Google services remain incomplete.

### EI.21: managed updates, integer shifts and exact JNI binding evidence

- Both Rust jobs in [EI.20 build 77](https://github.com/AH64-dll/armr/actions/runs/53042754875) passed, including all three source-built packed/range/high-register Activity launches and Windows profile reopen. On the Ubuntu release runner, the 128-helper-call interpreter control and cached modes gave the same computed result (8,384). In 21 paired samples per mode after warmup, medians were 28.139 and 15.417 µs per launch (45.2% lower). Sample ranges were 27.895–48.703 and 15.130–19.045 µs. APK loading was excluded; no claim about whole-app FPS or GPU hardware.
- The ordinary packaged Linux CLI prepared and launched an unsigned owned v1 Android app, rejected an independently launchable app of a different package without touching the installed payload or saves, accepted v2 of the original package, and launched it twice with its original guest log and finish event. The installed bytes were exactly v2, and host-seeded binary Unicode save files were unchanged throughout. This exercises updates without claiming a signed-publisher update or an app-created save.
- Implemented the nine standard 32-bit DEX shift forms. The previous installed release refused a fourth generated Android app at opcode 0x98. The new cross-host gate runs it and checks for a guest log and normal lifecycle after signed/unsigned, negative and wrapped shift counts; no hosted success for this new fixture is assumed.
- A registered native method can now be looked up using the mounted package, exact descriptor, static/instance bit, live registry generation and executable guest address. The existing owned mixed JNI test compares it to the real ELF export and exercises mismatches. This is binding evidence, not managed-to-native method execution or a general System.loadLibrary implementation.
- The Rust NativeActivity path handles AAsset_seek/getLength/getRemainingLength as their ARM64 equivalents, sharing cursors with the 64-suffixed calls. The hybrid host already handled these names. A source-owned guest and focused tests are included; a newly linked end-to-end ARM64 run of that fixture is still needed.
- Build 76's native Windows zero-payload JNI smoke rejected an unproven app Activity subclass while checking an offline request argument, after building the Windows executables. Consult actual mounted DEX metadata when checking reference arguments; a name alone is not proof. The zero-payload fixture supplies a declared framework Activity/Context instead, while retaining its independent checks on the original opaque application facade. No service success is invented and no production signature or gate is weakened.
- Added an optional Wine CLI rehearsal for the exact Windows ZIP. It is not yet run and does not prove native Windows, graphics, physical audio or a signed-game upgrade. Native release gates, normal mixed-APK execution, and real Google service integration remain outstanding.

### EI.22: distinguish an inert bundled library from a real native call

- [EI.21 build 78](https://github.com/AH64-dll/armr/actions/runs/53044771738) passed all nine Linux native checks, the 448-frame virtual PCM comparison, and the packaged Signal Garden on both explicit and automatically generated routes (1280×720, six colors at frame 18). The Linux and Windows Rust jobs both rejected an unsigned literal for the -1 guest seek test. Use the existing u64::MAX encoding; no runtime behavior or assertion changed. The previous EI.20 native Linux package and independent Windows/Linux Rust jobs remain archived evidence, not native Windows proof.
- Independently verified EI.21's official Linux archive digest and 204 payload hashes. Its actual CLI launched all four generated managed Activities (control, range, high moves, all nine shifts); each emitted the original Android log and finished. Its managed package-update check passed too. This is direct guest evidence despite the separate Rust test-source error.
- Actual first-party ARM64 *Lantern Harbor* update: Linux x86-64, SDL offscreen, software Mesa. Prepared v1 with the ordinary automatic native route, ran it, then replaced it using normal import --force with v2 of the same owned package. Only the source-built binary manifest changed (versionCode 1→2); the ARM64 ELF and notices were identical. The app's own save survived import byte-for-byte; installed v2 matched all four APK entries. The game's own logs and on-disk little-endian values agreed on visits **1→2→3** and lane 2. The first run sequence drew 167/154/167 frames; an independent rerun of [the reusable check](../../tests/migration/lantern_update_app.py) drew 159/168/166. These are render counts, not a benchmark, and not a signed-publisher game or Windows result.
- Managed activities can now use the same bounded DEX interpreter when their APK bundles an unused native library. Native members are not loaded; System.loadLibrary, native methods and unmodeled calls still require a shared managed/native runtime. The actual old CLI refused even the untouched supported DEX merely because an ARM64 ELF was present. Old-control testing verified the same DEX alone ran normally and an actual System.loadLibrary call alone was refused for exactly its unsupported method. The new gate requires the inert-library APK to run while the native-request APK remains explicitly refused; the latter is not a claim of JNI execution. The inspection report now distinguishes in-archive managed reading from host-native staging.
- AAudio requestFlush must have no effect and return an error inside an AAudio callback ([official NDK specification](https://developer.android.com/ndk/reference/group/audio#aaaudiostream_requestflush)). Unlike a stream close, flush has no destruction semantics. The Rust classifier and host callback entry now refuse it from both data and error callbacks of the active session. The actual ARM64 callback fixture has been extended without changing its expected 448 stereo frames. Local source checks passed, but this revised guest/callback pair still requires the hosted gate.
- The Windows archive's final acceptance still includes Wine and a separate real Windows/hardware trial. Commercial compatibility, a general managed/native loader and genuine online Google services have not been demonstrated.

### EI.23: batch EI.22 and localize the hosted Windows OpenSL failure

- [EI.21 run 78](https://github.com/AH64-dll/armr/actions/runs/53044771738) progressed beyond the earlier Activity error: the Windows native entry smoke completed and the standalone ELF/audio smoke then exited `0xC0000005` after an ordinary 48 kHz stereo player creation began. The last observed marker does **not** prove which operation failed. No Windows package or Wine result yet.
- The hosted Windows checkpoint opts into constant stage names around host audio, queue creation and publishing an OpenSL player. The ordinary release has tracing off; no guest content or private paths are added to logs. Fixed a separately observable unsynchronized counter shared by simultaneous player-creation diagnostics; this is **not** a claimed fix for the Windows failure.
- Seven full-string Windows expectations were describing displaced compatibility behavior rather than the assertions the executable actually runs. Updated their literal receipts for empty PackageInfo, real endpoint-or-typed-unavailable volume, measured-or-unavailable output properties, already-checked service exceptions, View/haptics and declared compatibility identity. Exit status, completeness checks and underlying positive/negative runtime assertions remain mandatory. No service/device is fabricated.
- The same batch runs EI.22's Rust test correction, inert-ELF managed app, refusal of a real unsupported native call, and AAudio flush reentry on the hosted operating systems where their gates exist. Not a Windows pass, a general managed/native bridge, or a final release.

### EI.24: an executable target for managed-to-native calls

- The new source-built mixed fixture declares an app-owned static native Java method taking and returning an integer. Its Android Activity requests the embedded ARM64 library, calls the method with 19 and -3, and can reach its success log only if the guest native code returns 36 and 14. The ELF exports the declared JNI name; its implementation is ordinary ARM64 addition, not a host answer table. Existing managed fixtures retain their previous bytes. This fixture defines an acceptance target, not a claim that a mixed Activity already runs.
- In [EI.23 build 79](https://github.com/AH64-dll/armr/actions/runs/53047007645), Linux native completed all nine checks, 448 ordered stereo PCM markers reached virtual ALSA, and the source-owned Signal Garden app produced a 1280×720 window. Both operating systems' Rust jobs passed, including the normal launcher accepting an inert ARM64 member while refusing an active, unsupported native call. Native Windows and Wine have separate gates.

### EI.25: test the native-call boundary separately from an Android Activity

- Ran the exact packaged EI.23 Linux CLI again. Five distinct source-built managed APKs reached their own log and lifecycle finish, including the APK with an unused ARM64 library. The active library-request control failed before staging. The new real mixed fixture also failed before staging, specifically because its Activity declares a native method. No ordinary mixed launch is claimed.
- Added an opt-in test of the missing native-call boundary: it checks an app-owned DEX declaration, resolves its JNI export in the provided ARM64 ELF, creates a real local class handle, and calls the translated guest on three integers. Linux CI reuses its pinned Dynarmic build and checks actual guest return values and absence of wrong targets. The test does not execute the DEX Activity, discover a host library, or enable general native binding. Build and execution of this new code are pending.
- Windows build 79 compiled, then exited during the normal zero-payload OpenSL check after entering host-source opening. No source-ready marker was observed. This narrows the location but does not establish whether DLL initialization, endpoint discovery, or stream opening caused it. The new opt-in Windows diagnostics report only constant stage names; ordinary output and all supplied host tests remain in force. No tested Windows package or Wine/hardware result yet.

### EI.26: real mixed-APK control and launch timing baseline

- Added a narrow opt-in linker mode recording only exact, declared static native integer method IDs of the selected app Activity. Existing managed admission still rejects native methods; declaration metadata is not execution. Hosted compilation and interpreter/provider integration for this change are pending.
- The source-built native control preserves the original positive APK byte-for-byte. A second otherwise identical APK changes only one byte in its ARM64 ELF instruction (+18 instead of +17); its DEX, manifest, and the caller's independently expected values remain identical. No substitute answer table. The whole managed Activity and altered arithmetic control still need execution in the integrated runtime.
- On the packaged EI.23 Linux CLI, 20 measured launches of the same source-built APK emitted identical log and finish events. Alternating freshly staged vs previously reused libraries (10 pairs after two warm-up pairs), subprocess medians were 2.121 vs 1.859 ms, p95 3.378 vs 3.160 ms; staging alone median 2.218 ms. File cache was not evicted. These are small-app wall-time baselines on this Linux host, not before/after code speedups or game FPS. See tests/migration/measure_managed_launch.py.

### EI.27: run DEX lifecycle code against a real mapped native method

- [Build 80](https://github.com/AH64-dll/armr/actions/runs/53048661691) executed the EI.25 direct DEX-declared ARM64 export under Dynarmic on Linux. Inputs 19, −3, 0 returned 36, 14, 17; wrong class and missing member were refused. Linux native 9/9 and 448 ordered virtual stereo markers passed; both operating systems' Rust jobs passed. This direct exercise alone does not execute the Java Activity.
- Added an opt-in end-to-end runner that opens the original APK once, binds its manifest to the selected package, and retains its one DEX and one exact-case ARM64 library under existing size limits. The Activity's actual System.loadLibrary call maps the admitted module; subsequent static integer calls use the same translated session and real JNI local frame. Overloaded, unmodeled and wrong-owner calls are rejected. Ordinary installed-game launch remains unchanged.
- A hosted gate will run both APKs from EI.26. It requires the original Activity to make two real calls and reach its own log and finish, and the otherwise-identical +18 variant to make one call, take its own non-success branch, log no success and finish. A host error is not accepted as a passing negative control. The broader Java framework, commercial games, general mixed APKs, and native Windows/Wine release are not implied. Await hosted results before treating this integrated stage as working.

### EI.28: keep Windows audio device ownership alive and distribute the Linux mixed diagnostic

- [Build 80](https://github.com/AH64-dll/armr/actions/runs/53048661691) passed the two Rust jobs and the Linux native job (nine native checks, 448 ordered virtual stereo frames and the original packaged 1280×720 Signal Garden). The separately invoked original ARM64 JNI arithmetic method returned 36, 14, and 17 from 19, −3, and 0. That direct method test is not a full Activity launch.
- Its native Windows runtime built, but its normal no-device path stopped at a second default output query. The pinned [CPAL 0.15.3 WASAPI source](https://github.com/RustAudio/cpal/blob/v0.15.3/src/host/wasapi/device.rs) retains the endpoint enumerator created on its first calling thread. Keep the Windows host's endpoint queries, stream creation and stream release on a single retained audio-owner thread. Failed queries still return unavailable, streams close on last-source release, and a timed-out admission cannot leave a stream installed. Linux retains its existing device path. This is a candidate fix pending a fresh complete Windows gate, not a claim of working physical speakers.
- Stage the opt-in mixed Activity diagnostic executable alongside its actual owned Dynarmic shared library; run normal and changed-native APKs from the freshly extracted Linux package with the build-directory library environment removed and record its dynamic dependencies. No APK or test game is included in the package. The ordinary launcher remains unchanged. [Build 81](https://github.com/AH64-dll/armr/actions/runs/53049838914) is the separate EI.27 source run; it does not test this packaging change.
- The exact Windows ZIP, when available, still needs the separate Wine rehearsal and then a native Windows hardware test; neither is implied by the source change.

### EI.29: retain the explicitly requested ARM64 member and exercise a real Application Context

- [Build 81](https://github.com/AH64-dll/armr/actions/runs/53049838914) passed both Rust jobs and the direct real JNI integer call with the original ELF. The integrated Activity did **not** run: the default managed archive projection discarded every lib/ entry, including the opt-in requested ARM64 member. Use the same checked APK handle and retain that single validated exact-case member only for the explicit mixed path. The ordinary managed projection and all extraction restrictions remain unchanged. The added test distinguishes selected, nonselected, and wrong-ABI records.
- The bounded managed runtime now models an Application context as distinct from its Activity; looking it up again returns the same Application identity. Supported Context package/resource queries still use the real package and resources. A separately compiled original D8 Java APK uses the Application context for its own version and missing Play services, chooses offline mode, and finishes. This is expected behavior to verify, not functioning Google sign-in or Play services. On the previously packaged EI.23 the real launcher refused this exact APK before preparation, explicitly naming the unmodeled getApplicationContext() call. The four expected application-generated logs and finish are checked on the fresh packaged Linux CLI; no framework stubs are packaged.
- [Build 82](https://github.com/AH64-dll/armr/actions/runs/53050802205) native Linux stopped during toolchain setup, before the new package was tested: Rust 1.85.1 reported a clippy-preview install conflict. Pre-initialize the pinned toolchain before independent Ninja Cargo rules run. No checks are skipped. Native Windows audio, packaged mixed-Activity results and authenticated services are not inferred from these source changes.

### EI.30: separate reusable trusted mixed-APK runner from fixture assertions

- One shared Rust native provider binds an admitted single-method Activity's own DEX, logical ARM64 library, Java declaration and mapped native entry. The optional developer runner reports what happened without hardcoding a particular package, method, expected app marker or native call count. The separately preserved original acceptance executable still checks its original expectations.
- Inspected three generated input archives, not execution: original `1fe835faa596152582303eb9355a2ce331076c839a26e5c1e56ae95012a1c6cb` remains unchanged; different package, Activity, dynamic export, log tag and logical library `0aaeeacf7523abf0a044e5bf1941a717726748fd8e151de8df4bc73e77ec8213`; same identity/DEX, altered native instruction control `5422112332cc02aed0b9967239969c78a2a46e979c79df2b90e26ffcb35fbbd0`. No APK is redistributed with the runtime.
- [EI.29 build 83](https://github.com/AH64-dll/armr/actions/runs/53051672049) tests the single-member fix and Application Context, not this later generic runner or second app. Keep an explicit future checkpoint marker for the newer packaged run rather than replacing the pending build in GitHub's concurrency group.

### EI.31 — separate archive size from code size; investigate the native Windows draw

An asset-heavy APK is not necessarily a large program. Ordinary managed admission now indexes a regular APK up to 512 MiB, with finite bounds of 16,384 entries, an 8 MiB central directory and 1 GiB total advertised expansion. It reads the selected members via the same open handle; importing copies the original APK as one streamed file rather than extracting unused assets. This does **not** enlarge any interpreter, selected ELF, DEX, manifest, resource or layout payload limit. It does not implement more Android APIs. The launcher distinguishes the archive envelope from program admission.

* Prior Linux binary, same explicitly generated fixture: **9,464,418 bytes**, 139 archive members, SHA-256 `e771289ba368782c417104c2c8b0c15996769e36b5830368bd0f3450d52b46a2`; embedded DEX is the 776-byte owned control, byte-identical. Previously refused before staging: `managed APK exceeds the 8 MiB file budget`. Its new packaged acceptance requires real app log output, orderly Activity destruction, an unchanged retained base APK, and zero extracted inert assets. New results require the marked hosted run.
* For Windows [run 82](https://github.com/AH64-dll/armr/actions/runs/53050802205), repeated default audio-endpoint queries completed with no output device, OpenSL published its queue/player under the no-device path, and both native ELF64 gates passed. The next independent blocker was a black first ordinary triangle: the Windows driver reported `GL_INVALID_OPERATION` at `glDrawElements`. The positive pixel requirement remains unchanged. A previously known-good buffered texture draw had already passed, so no guest-facing production graphics change is justified by the error number alone.
* No real game, physical audio, Linux/Wine parity, or native Windows package claim from this source checkpoint. Earlier F-Droid package investigations and hardware/Wine release gates remain open.

### EI.32 — restore the actual PackageInfo long-version return

The packaged Linux build from [EI.29 / run 83](https://github.com/AH64-dll/armr/actions/runs/53051672049/job/164275736478) executed the same-APK Java/ARM64 Activity twice with independently different guest instructions. Original: two native calls and its completion log; altered ELF: one native call and no completion log; both finished. Both results repeated in an extracted runtime with no build library paths. The separate owned Java Application-context test passed admission but failed at its actual installed-package long version lookup. The EI.29 integration had accidentally removed the dispatch arm that returns the real manifest version for the verified PackageInfo object. This restores that existing arm exactly, preserving the newer receiver validation. The separate test still requires the actual Java app to catch absent Play services and select offline mode. No replacement value for a missing package, networked service or sign-in result is supplied. CI must rerun before promotion.

### EI.33 — actually inspect a concrete Activity superclass; separate Linux workload timings

The DEX route has an intentionally narrow continuation for a launcher class extending **one** class in its own Java package, rather than requiring every launcher to directly extend Android Activity. It accepts the intermediary only after decoding its body and proving that its only accessible constructor calls the real Android Activity zero-argument constructor on the same receiver and returns. No extra class, interfaces, fields, overriding methods, static initialization or side effects are discarded. The child must call the verified immediate constructor; inherited lifecycle calls keep the normal Android state checks. This does **not** implement AndroidX, GameActivity, SDL or arbitrary subclass behavior.

Two real, self-authored D8 APKs were compiled from Java. Both have two class definitions; the child is identical and invokes its immediate base constructor and base onCreate. The positive parent contains exactly invoke-direct and return-void (DEX SHA-256 `7b3d1f18fd975f0b501a58f436331f301e420266166ac2af6a6db599fdf5fdab`); a negative parent also logs an observable message (`c596e10981f31c0007964df1f36403c52307f471afdbbfa68f2c77a5da04c01c`). EI.23 refused both at the direct-parent rule. Packaged verification requires the positive child to log and finish and the nontransparent parent to be refused *before* staging. Source and old rejection are established; new execution awaits CI.

The workload benchmark `tests/migration/measure_asset_envelope.py PATH_TO_ARMR` separates first preparation (including streaming, sync and subprocess) from launching an already-prepared library. It alternates at least nine pairs of the exact same owned DEX in a small archive versus one with 9 MiB of inert assets, verifies the retained DEX and real guest lifecycle, and reports median/P95 plus samples with inherited caches. The old executable was observed refusing the large case and the benchmark correctly published no timings. Compare these as two workloads, not as an FPS change or a performance result for a commercial game.

### EI.34 — packaged verification of the two source checkpoints

[EI.31 / run 84, native Linux](https://github.com/AH64-dll/armr/actions/runs/53052999497/job/164279741667) imported and ran the 9,464,418-byte owned asset-heavy APK through the normal commands. Its DEX was unchanged, it reached its own expected log/finish, the retained archive hash matched, and unused assets were not extracted. Two distinct ordinary Activities also each executed two genuine ARM64 JNI calls and logged their own result in the trusted mixed runner; changing one ELF instruction produced one call and no completion log. Both hosted Rust jobs passed. The packaged Linux run still correctly failed the separate Application-context scenario at the version dispatch that was fixed **after** that build in EI.32; no new artifact was promoted from it.

This marker builds the EI.32 correction and EI.33 inheritance work together. The positive real D8 child, the rejected side-effecting base, the real missing-services offline path and asset workload timings all remain assertions to run, not already-passing claims. Hosted native Windows and the subsequent Wine test on the exact Windows package are separate gates.

### EI.35 — keep unused client inputs out of the host draw, not out of the guest VAO

[Native Windows comparison from run 84](https://github.com/AH64-dll/armr/actions/runs/53052999497/job/164279741199): ANGLE, Microsoft Basic Render Driver, D3D11 / ES 3.0. The original indexed triangle failed with GL_INVALID_OPERATION; the actual linked shader used only one of two enabled slots. In that **same context**, temporarily disabling only the unused slot allowed both the CPU-index draw and a VBO/EBO control to draw the exact same RGBA **62,62,76,86**, with no draw or read error. The Windows test deliberately kept its original failure; neither control was substituted as a pass.

The shared client-attribute staging layer now temporarily disables previously enabled slots only when the current linked shader's reflected locations prove they are unused, then restores those enable flags in the same VAO. It also accounts for nonsquare ES matrix inputs. The all-buffer fast path acquires no new program-reflection queries, and no substitute buffers, host pixel, or new guest pointers are installed. The mandatory test still requires the real original draw to produce a nonblack pixel; it now also checks the guest's GL error, host vertex metadata after rendering and the guest-visible enable bit. **Actual success requires the hosted native run for this commit.** This is separate from hardware, Windows packaging, Wine and general Android compatibility.

### EI.36 — remove manual library-name guesses from the single-library trial and read a real PackageInfo field

The trusted mixed developer runner now accepts the APK alone and scans the same bounded, already-open archive index for exactly one canonical direct ARM64 library. It rejects zero candidates, ambiguity and anomalous casing. Nothing is loaded until the Activity's actual DEX requests that same logical name; the single owned Java declaration, real mapped machine code and all size limits remain mandatory. The explicit-name path is preserved. This is a shared improvement to the mixed pilot, **not** ordinary mixed-game import, arbitrary native loading or multi-library Android execution. The extracted-package gate exercises both app identities, changed code, a two-library refusal and a no-library refusal. The installed managed path separately retains its package pin and payload/save lease through its callback.

The managed DEX runtime now recognizes only the exact, read-only framework field `android/content/pm/PackageInfo.packageName:Ljava/lang/String;` via `iget-object`, on a real successfully looked-up package-info receiver. Its value comes from the actual installed manifest, not the requested string or a guessed service. A real compiled, self-authored D8 Activity (DEX 2,536 bytes, SHA-256 `b22ec2923d8f8769c6f397eff04933e471fbd3cc3c1dcaedba85564ce4961a94`) reads that field at onCreate code-unit 60, uses it for a second package lookup and logs its observed name. The separate check for absent Google Play services and offline fallback remains. Original DEX inspected locally; results in the new package require the hosted gate.

Two archive filters no longer lowercase entire entry names just to compare the ASCII `.dex` suffix. The opt-in release benchmark alternates 31 paired trials on the same 12,000 prebuilt names and checks equal match counts; this source checkpoint makes **no measured speed claim**. Use the independent real APK preparation and launch timings for broader context.

### EI.37 — independent release check of the real mixed and identity paths

[EI.34 native Linux / run 85](https://github.com/AH64-dll/armr/actions/runs/53054285162/job/164283802677) passed **9/9** native checks, all **448** ordered owned stereo frames on virtual ALSA and the extracted Linux runtime checks. The repaired app observed its real installed version **41**, caught missing Play services and chose offline mode. The original two-class Activity logged and finished while its alternative parent with observable initialization was **refused before staging**. Both Rust host jobs passed. The extracted Linux archive at `08a92c50422be9808e88f94e4330cf976ab6c2fe` measured 73,232,377 bytes, SHA-256 `9c4339767c6e4a7328c735d11652c6aaa24140a33301f848e83fb3f472b0920f`, with all **207** listed files verified and an independent original mixed app run. The native Windows job reproduced the independently diagnosed inactive-slot fault; EI.35's production fix is under separate [run 86](https://github.com/AH64-dll/armr/actions/runs/53054886501) and is not implied by the Linux success.

One actual Linux CLI, nine alternated paired trials: the 2,350-byte control archive took a median of **2.34 ms** to prepare and **1.31 ms** for a fresh-process launch. The 9,464,418-byte archive containing the identical DEX and unused assets took **33.75 ms** to prepare and **1.97 ms** to launch. These workloads include process/copy/sync costs and inherited OS caches. This is not a before/after software speedup, frame rate, or physical-hardware measurement.

The next release checks EI.36. For its newest D8 fixture, the previously working EI.34 binary actually refused preparation at **unmodeled or read-only instance field**. Its mixed runner without an explicit library did not run, while the explicit name executed 22 steps, two native calls, one retained session and the original app log. The next acceptance uses the earlier byte-identical fixture without that name, two independent identities, changed-code control, and explicit missing/multiple-library refusals. No new pass is inferred in advance.

### EI.38 — verified Linux evidence and stale Windows acceptance marker

[EI.37 native Linux / run 87](https://github.com/AH64-dll/armr/actions/runs/53055735824/job/164290851675) passed all nine native checks, both independent automatic mixed APK identities, the altered-ELF control and the multiple/no-library refusals. The exact downloaded package commit was `1e546dcd2e5249a947a49464e85a6df39734db7f`, 73,270,111 bytes, SHA-256 `4318e27956cc4c04fda514f7517082fff5ff35edc99777982f35b6218d380aff`; all 207 listed files verified. Independent local execution through that extracted executable reproduced both 22-step, two-call, one-session successful Activities and the 13-step, one-call, no-log changed-native-code control. Both Rust host jobs passed. The actual D8 Activity reported `dev.armr.paperlantern`, its real version 41, caught the absent Play services and chose its own offline path.

[Linux release-mode measurements](https://github.com/AH64-dll/armr/actions/runs/53055735824/job/164290851991): 12,000 identical prebuilt archive names, 3 warmup pairs, 31 alternating measured pairs, both classifiers counted exactly 4,800 DEX names. The allocation-based suffix filter median was **269,359 ns**, the new ASCII suffix filter **23,134 ns** (~11.6x on this narrow workload). This is a real before/after CPU comparison, not game FPS, full archive throughput or owner hardware evidence.

[Native Windows run 86](https://github.com/AH64-dll/armr/actions/runs/53054886501/job/164287628451) and [run 87](https://github.com/AH64-dll/armr/actions/runs/53055735824/job/164290851985) now pass the full native GLES gate, including the original indexed-draw fix; the desktop JNI executable also exits 0 after actual field, final-field rejection, object alias, null, missing-field exception, reflection and cleanup assertions. The subsequent PowerShell gate still expects an obsolete summary asserting public static field access was refused. Updating that exact evidence expectation must preserve the malformed-access, immutable-field and exact current real-field checks. The following native/packaging steps, actual Windows game and Wine package acceptance remain open until they really pass.

### EI.40 — shared mixed Activity observation API (source)

The same verified single-library developer runner now delegates its native provider startup, managed execution, counts and explicit native cleanup to a reusable feature-gated Rust API, `run_owned_mixed_activity(OwnedMixedActivity)`. It validates admitted manifest identity before starting and reports both the managed observation and session/call/load counters. Both the run and native finish errors remain visible; an observation is not emitted when either failed. The existing independent original/alternate/altered/ambiguous/no-library gates stay intact. This source checkpoint is not yet tested and does not make the installed mixed route or multi-library Android games supported.

### EI.41 — explicit installed mixed route, transactional replacement and integer DEX operations

[EI.39 / native Windows run 88](https://github.com/AH64-dll/armr/actions/runs/53058594444/job/164297753170) passed the complete zero-payload native gate, including desktop JNI and two guest threads, and built a Windows ZIP (recorded SHA-256 `c91473523fc1643cb20ed94fc53dc5eb45aa6c0e0c1b3cb523bb85da97361284`). The following importer rehearsal failed because its own synthetic legacy profile omitted the now-mandatory `package_name`; the exact existing Linux CLI reproduced that refusal, and the fixture with only that field added imported the original dummy bytes. The strict real profile validator is unchanged for missing identity. The package was **not uploaded or accepted** at that failing run; Windows game, Wine and owner hardware remain open. Both Rust jobs and native Linux passed.

An explicitly opted-in `armr prepare-managed --trusted-owned-mixed-apk APK NEW_LIBRARY` creates a distinct generated `managed_mixed_pilot` driver profile. The original Java-only option is unchanged. Preparation is nonexecuting, retains the APK under the existing transaction, checks the manifest/package pin and admitted class/version/DEX/ELF/logical library after copying, and rejects malformed selected ARM64 ELF load plans. Forced reimport validates mixed DEX layout before publication; the ordinary generic host and old Java-only route cannot launch this driver. The separately enabled Linux CLI mixed runner holds the normal payload/save lease through the shared provider and explicit finish. The same one-native-library, one-static-jint and bounded-code restrictions remain. The packaged gate now tries two actual APK identities, replacement by altered guest machine code, no-trust rejection, wrong trust option rejection, missing/ambiguous/bad ELF before staging and invalid updates preserving harness-owned save and payload bytes. A harness-written save sentinel tests host preservation, **not guest save functionality**. Windows builds without the mixed native provider explicitly refuse running it. No claims about general AndroidX, many libraries or commercial game launch.

The shared DEX subset now admits standard 12x `neg-int`, `not-int`, `neg-long`, and `not-long` with wrapping signed semantics and typed complete register pairs. Reverse subtract `rsub-int/lit8` already correctly computes literal minus register (see [official Dalvik bytecode reference](https://source.android.com/docs/core/runtime/dalvik-bytecode)); it remains unchanged and now has an explicit test. The owned integer Activity fixture checks actual results including signed overflow and long high words before emitting its observed log. The previously verified EI.37 executable genuinely refuses it at opcode 0x7b. Candidate source passed Rust formatting and Python syntax checks only; this checkpoint runs genuine new hosted package tests, not a claim those have passed.

### EI.42 — measured single-lookup asset receipt construction

The Go performance review removed a redundant `BTreeMap` lookup for each new stored/compressed asset-index entry, retaining exactly the previous case-fold aliases, duplicate semantics, byte/count limits, and canonical encoded receipt. New-entry cost is computed only in the vacant branch. A source comparison confirmed the benchmark's test-only old record body is identical to the previous implementation. Pinned Rust 1.85.1 compiled the **actual asset-index module** with the exact unchanged repository path validator, in isolation (no native engine rebuild). All three normal equivalence checks passed; each benchmark pair checks byte-identical full encoded receipts.

Three 31-pair alternating release-mode runs on one local Linux logical CPU, 3 warmup pairs per workload, 12,000 prebuilt names:

| workload | old median (ms) | new median (ms) | paired wins |
|---|---:|---:|---:|
| unique, run 1 | 6.490 | 4.783 | 31/31 |
| unique, run 2 | 6.496 | 4.957 | 28/31 |
| unique, run 3 | 6.611 | 4.967 | 30/31 |
| duplicate-heavy, run 1 | 3.396 | 3.270 | 20/31 |
| duplicate-heavy, run 2 | 3.452 | 3.252 | 18/31 |
| duplicate-heavy, run 3 | 3.427 | 3.296 | 22/31 |

The unique path paired median improvements were 23.46%, 21.80%, 24.48%; duplicate-heavy improvements were smaller (1.62%, 1.79%, 3.76%) with mixed wins. Only the record loop is timed, not input generation or encoding. These are **actual local Linux CPU measurements**, not whole APK import or commercial game FPS. The normal Linux Rust CI release job will repeat the exact benchmark and print raw samples. This source-only checkpoint does not trigger another heavy build while EI.41 is running.

### EI.43 — shared static JNI admission and real manifest version-name field

[EI.41 / run 89](https://github.com/AH64-dll/armr/actions/runs/53060285540) completed **all four jobs successfully**. Linux ran the exact packaged real installed mixed original and alternate APKs (22 managed steps, two native calls, one native session), and forced replacement by changed ELF instructions (13 steps, one call, no success log). The harness-owned save sentinel and exact replacement bytes survived; no/legacy trust, ambiguous, absent or bad ELF and corrupted, wrong-package or bad-ELF reimports were explicitly refused, preserving payload and save. The expanded standard int/long unary DEX fixture also emitted the original observed log and finished. The downloaded Linux archive commit was `2280ebb22d0be2eeaee9a5d09c94c5167a45c225`, 73,858,313 bytes, SHA-256 `cb5877c37b93c4a62f0939c39da046973251d3f9ed0f69d8daab72957b5ede2b`; all 207 files matched. Independently executed its new installed mixed preparation, real native calls and update/save sentinel again.

The [Windows job](https://github.com/AH64-dll/armr/actions/runs/53060285540/job/164303360377) passed the full native core, the actual PowerShell transactional importer, and both existing/generated native Signal Garden profile runs. The actual packaged Windows game rendered 63 and 65 frames respectively, captured 1280×720 pixel evidence with six sampled colors, and stopped/cleaned up normally. Native runner audio output reported unavailable, so physical sound is **not** verified. The exact downloaded ZIP is 9,951,571 bytes, SHA-256 `8f92431f891607cfbdb21b7d7515684237a660bdce19a38d69b480d173a3c620`, all 279 packaged files verified using the exact tested source commit. Wine rehearsal of that exact ZIP is a separate pre-release gate; owner native Windows/physical audio/hardware and commercial apps remain unverified.

The independently executed EI.41 Linux CLI exposed a real transactional admission gap: an owned valid AArch64 ELF with only its exact JNI export renamed was prepared successfully, then failed on launch with `Protocol: opening native session: MissingEntry`. The new source shares the same nonexecuting static JNI export validation between package admission and the runtime, preserving typed failures, exact short/long symbol lookup, dependency/relocation and initializer/hook refusal, and all native execution bounds. A wrong-export replacement is now tested alongside bad ELF, missing and wrong-package controls; invalid replacement must be rejected before publication and prior payload/save bytes remain. This is one bounded owned static method, not support for arbitrary native libraries.

Managed `PackageInfo.versionName` now reads the exact matching own application's literal or actual invariant resource from its parsed manifest, on the exact modeled field/receiver only. A missing attribute returns actual null; a declared unresolved resource fails explicitly, never returns a guessed version or null. The original Android Activity compiled by D8 8.3.37 for the literal/omitted inputs has identical **2,592-byte** DEX (SHA-256 `aa2231748f7ef8fca7229bf3d82f05149ad8ea710d046e4cd241e3951044a62f`); the previously verified EI.41 executable refused preparation at unmodeled/read-only field. Its manifest inspector identified the same-DEX control as a true resource reference `0x7f010bad`, unavailable. The new hosted gate checks both actual values and that typed unresolved-reference control, preserving its genuine missing Play services branch. No general Google service access, Android ART, commercial title or final Rust migration is claimed.

This source checkpoint combines EI.42 measured asset-index work with the exact owned JNI admission and versionName changes, pending hosted execution; no new source-only claim is treated as runnable.

#### Exact EI.41 Windows ZIP: Wine rehearsal

The Windows archive at EI.41 was preserved and independently verified (279 files, SHA above). Private Debian Wine 10.0 was obtained and the package verifier passed on Linux. The cloud's Xvfb could not establish local sockets; Wine's fresh-prefix preparation aborted before ARMR, and a separate Wine built-in `cmd.exe /c ver` from a fresh prefix confirmed the environment limitation: `wineserver: socket: Operation not permitted`. This is **not an ARMR Wine failure or pass**, because the runtime did not execute. No attempt is made to bypass cloud socket restrictions.

A dedicated standard Ubuntu GitHub Actions rehearsal now downloads only the exact successful Windows artifact from [run 89](https://github.com/AH64-dll/armr/actions/runs/53060285540) using read-only permissions, verifies the recorded SHA and exact tested checkout, and exercises Wine in a disposable prefix with a virtual X display. It does not rebuild or alter the Windows ZIP. It requires real managed guest launch/finish, transactional replacement and owned save-sentinel preservation, then attempts the real ARM64 Signal Garden native graphics capture and reports actual DLL-load/physical-audio limits independently. Only observed successes count; this is separate from Windows CI and the owner's native hardware.

EI.43 run 90 surfaced a Rust compiler error (E0433): the new versionName field matcher used the nested implementation module path at crate root instead of the established public ManagedField re-export. The source is corrected to reference that public type exactly; no runtime assertion or behavior is weakened. One non-cancelling next build is queued while the prior run completes. The previously all-green EI.41 binaries remain the accepted development checkpoint.


#### EI.45: Windows mixed-route packaging parity and hosted Wine evidence (source)

The exact EI.41 Windows ZIP passed all 279 checksum entries on standard hosted Ubuntu Wine 9.0 (Xvfb, llvmpipe). [Wine rehearsal 1](https://github.com/AH64-dll/armr/actions/runs/53062886408) ran built-in cmd and the unmodified packaged CLI; actual managed Activity onCreate/finish succeeded. Force reimport preserved replacement bytes and the harness-owned save; invalid replacement refused. The original Windows ARM64 Signal Garden host mapped its ELF, created a window, loaded the packaged audio DLL, produced one 1280x720 presentation and clean shutdown, but the two-second render deadline reached only one frame. Frame-18 BMP was absent, so the overall gate **failed**; physical audio is not evaluated. A second exact-artifact rehearsal allows up to 120 seconds on the software backend, retaining frame 18, nonuniform capture and clean exit requirements. No executable bytes change and no unrelated build is triggered.

Windows MSVC build now has explicit opt-in `-OwnedMixedActivity`: a shared bridge DLL built with the existing pinned Dynarmic target and import library, scoped Rust linker flags, and the same switch forwarded through the core-only test rebuild. The package requires the actual x64 bridge DLL (not its import library), verifies hashes, and exercises the same ordinary installed mixed Activity test as Linux before upload. The isolated importer test copies the matching bridge DLL, which avoids false failure due to the deliberately isolated CLI deployment. Default builds remain unchanged. These are reviewed source changes; no Windows mixed binary is claimed until the exact new full gate succeeds. Earlier packages stay independently verified against their own source snapshot.


#### EI.46: shared one-library JNI state and standard 22s DEX arithmetic (source)

[EI.44 #91](https://github.com/AH64-dll/armr/actions/runs/53062886268) finished **all four jobs green**, with Linux native 9/9, 448 ordered virtual-ALSA PCM values, both native/managed owned app paths, both Windows Signal Garden profile routes and exact captured 1280x720 frame 18. Actual wrong-export preparation and reimport refused with original bytes and save preserved; real D8 versionName literal release-41, missing null and unresolved reference explicit refusal passed, with no fictional Play services. Linux paired release CPU evidence: 31 unique asset-index trials median 5.225→3.936 ms (24.7% reduction), duplicate-heavy 2.547→2.497 ms (~2%); managed helper 28.181→15.258 us (21 pairs), DEX suffix 231.720→22.846 us (31 pairs). These are narrow CPU-path measurements, not commercial gameplay FPS. The new EI.45 Windows mixed package opt-in is still unverified until the next run.

The ordinary trusted-owned mixed route now admits 1..=8 distinct same-owner static `(I)I` declarations, one selected hook-free ELF and original single DEX. All methods' exact executable exports are checked together before staging. Overloaded native names, missing exports and hooks/dependencies remain refused. The Rust provider opens one driver mapping, verifies each address against the actual mapped code; each named call uses only that retained validated PC and the same total 16-call budget, while repeated load requests reuse the session. An independently authored real Java/D8 Activity and Android NDK-built ARM64 library test two JNI functions sharing mutable guest state (set 5, add 3→8, add 4→12), two load requests, one session, actual genuine log/finish; changed add offset must suppress the success marker. A missing second export must refuse both fresh prepare and forced update without changing previous payload or harness-owned save. This is not arbitrary signatures, cross-library linking or general Android compatibility. The test also compiles signed 22s arithmetic on the caller result, with D0/D1/D2/D5/D6/D7 added in source; divide/remainder remain unsupported without proper Java ArithmeticException semantics.

Observed independently with genuine D8 8.3.37: the arithmetic Activity's DEX is 1,120 bytes, SHA-256 `142e4569ba5983644f14dd81ef993603cd0e5e88700e6372a70359a51b904b8a`; EI.41 rejects it before staging at standard opcode 0xd0. Removing only two arithmetic expressions/comparisons yielded a 1,096-byte DEX `7ab15fd9dd2ac1bdf65015a87ca18c7519d4828d218d1b29da4dbd47d5a60d18`: the old package staged the intentionally single-export control but actual runtime refused the two declarations before guest output. This identifies real compiled-program barriers, not a completed new APK launch. The fresh positive D8/NDK application must still pass on both packaged hosts. The new Windows/Linux binaries are not claimed until that gate passes.

One reviewed audio proposal would auto-stop a stream on a STOP callback. The [public Android header contract](https://android.googlesource.com/platform/frameworks/av/+/refs/heads/main/media/libaaudio/include/aaudio/AAudio.h) explicitly requires the application to additionally request pause or stop; existing final-buffer delivery is preserved. The proposed semantic change was rejected rather than replacing a passing behavior. The next performance candidate is repeated layout-admission scans, but it requires measured end-to-end loader relevance and equivalence before any optimization.


#### EI.47 own SDK metadata coverage + actual native update portability (source)

[Exact EI.41 Wine rehearsal 2](https://github.com/AH64-dll/armr/actions/runs/53063799935) **passed**, with the same unmodified Windows archive SHA-256, 279 package checksums, real managed Activity lifecycle/force update/refusal and harness save bytes, real native Signal Garden 20 presentations, frame-18 BMP 1280x720 with six sampled colors, clean shutdown and observed packaged audio DLL load. Wine 9.0 software llvmpipe, 120-second render budget; native hardware and physical audio remain unverified. Newer EI.44 accepted CI binaries were independently verified and preserved; its exact Windows ZIP has not been rehearsed under Wine. The EI.46 build remains in progress while this source is prepared.

Actual Android ApplicationInfo metadata is new scope: exact own Context.getApplicationInfo, PackageInfo.applicationInfo and read-only minSdkVersion/targetSdkVersion/packageName (including documented inherited PackageItemInfo.packageName declaration for ApplicationInfo receiver). Literal/omitted metadata uses Manifest::effective_min_sdk and effective_target_sdk; no arbitrary host packages, no made-up SDK levels, no reference identity claims. The existing managed refusal for SDK metadata resource references remains intact, with a precise error before staging. Real compiled D8 8.3.37 original authored Java Activity (compile-only correct declarations, never shipped) is 1,976 bytes SHA `0cfedac0dd3e445b38817629ab227d424d778f923cd608e22b2fd2dbb8b2439b`. On the actual accepted EI.44 CLI all three manifest variants were correctly parsed (21/31, min21 with omitted target, both omitted), but preparation refused the actual getApplicationInfo call in that DEX; the same-DEX typed target reference 0x7f010bad remained unavailable and refused. Hosted acceptance compiles against the official installed Android platform jar and D8, verifies actual package identity and all three default/literal cases plus genuine missing Play services and refuse-before-stage for unresolved target metadata. No whole Android SDK or Google-service support is claimed.

Both hosted packages will additionally launch the source-built original NativeActivity game Lantern Harbor, using the installed normal Android NDK/native_app_glue and normal generated worker route, preserving actual app-generated binary save visits 1→2→3 with exact v2 APK member bytes. The unchanged Linux test previously passed; Windows is a new independent real gate, not a claimed pass. All artifacts upload only after the new checks.

Independent Go source re-review caught an actual initialization-order defect in EI.45/46 Windows opt-in builder: the required DLL and import-library file check referred to variables assigned a few lines later. The paths are now initialized with the other native build paths before any checks; no checks were removed. The running EI.46 job is still its own exact commit, so do not call it passed or reset it.


[EI.46 run 92](https://github.com/AH64-dll/armr/actions/runs/53064762903) completed both Rust workspaces and native Linux successfully. The genuinely compiled D8/NDK two-method fixture on the exact packaged Linux run reported **31 steps, 3 distinct JNI calls, 2 loads, one session and one actual guest log**, verifying shared native state. Changed native bias reported 22 steps with the same 3/2/1 counts but no success log. Missing second export refused both prepare and force update; existing payload and save bytes preserved. Both ordinary native Signal Garden routes captured frame 18 at 1280×720, 448 virtual PCM markers passed. Native Windows built all 303 CMake targets including the real `armr_dynarmic_owned.dll`, then failed precisely at the independent review's null Path argument in Build-ArmrAarch64.ps1:359, before Rust CLI link. Fixed path initialization order in EI.47; retry one batched dual-host gate, not a claim of Windows mixed execution. EI.46 latest tested Linux and EI.44 latest tested Windows remain separately recoverable.

Add standard DEX long and/or/xor, shl/shr/ushr 23x and /2addr forms from the [official Dalvik opcode table](https://source.android.com/docs/core/runtime/dalvik-bytecode). Bitwise uses two initialized long pairs, shifts use one long plus one int masked to 63, and overlapping destinations read both operands first; divide/remainder remain unsupported. Genuine locally compiled D8 8.3.37 Java/Android Activity computes six results from actual manifest versionCode 41 (DEX 1,472 bytes, SHA `ed8b55df4dd4dd3e0c32e54cb0581741eb22076896dcca50200ea520d135c6fa`). EI.44 refuses it before staging at actual standard opcode 0xc0. Both packaged hosts must run it from the official installed Android SDK/D8 compile and emit the true arithmetic result/finish. This is ordinary bytecode work, not special-casing a game.

Another performance candidate is redundant layout span scans during admission, but the next release measurement first times genuine D8 APK parse+validation vs validation-only on the same already parsed program, 3 warmups and 31 alternating raw pairs, each exact outcome checked. No candidate code is deployed or speed improvement assumed until its share of actual work justifies it.


#### EI.48: verified EI.47 Linux, isolate Windows D8 host JDK failure

[EI.47 #93](https://github.com/AH64-dll/armr/actions/runs/53066277464) finished both Rust workspaces and native Linux strong green. On the actual packaged Linux host, the official SDK/D8 ApplicationInfo fixture logged literal SDK 21/31, omitted target 21/21, both omitted 1/1, correct own package and real missing Play services. Same DEX with unresolved target resource refused before staging. Actual long arithmetic Activity passed (official SDK D8 SHA256 `52c9be61d1263468e792fe33fe00c4126cc2a523bd4f67d75f81afef01caa83e`). The same-map two-method D8/NDK JNI proof remained green. Native Signal Garden captured real frame 18 at 1280x720. The original NativeActivity Lantern Harbor real game produced 184/186/185 guest frames, verified on-disk game-generated visit values 1→2→3 and lane 2, and exact retained v2 APK files; no claim for signed publisher updates or real hardware. Its latest exact Linux archive had 207 checksum entries and SHA256 `cbffb24fb3dd8e580d1c9cb6e611a3dcc5549ab5bd47a0eb008b28d38f173b4c`.

Actual genuine D8 APK admission measurement on Linux (31 alternating pairs) found whole APK parse+validate median 63,385ns and layout-only 3,406ns (~5.4% share), therefore do not deploy speculative duplicate validation optimization. The already measured unique-index improvement held at 4.916→3.712ms (24.5% reduction, 31 samples); not gameplay FPS.

The Windows native MSVC build and core gate passed, isolated importer and both real NativeActivity Signal Garden profile routes passed. The actual extracted DLL-linked mixed CLI ran original and alternate 22-step Activity/JNI fixtures, and altered 13-step control, correct two/two/one calls and one retained session, genuine/no-control logs. **Only the next host D8 compilation failed**: Java selected on PATH was Java 8 (class version 52), but installed D8 is compiled with class version 55. JAVA_HOME was already the chosen JDK17/21; PATH was not updated. The independent Go worker's fix explicitly validates java.exe and javac.exe in that exact JDK, prepends its bin to GITHUB_PATH and to the D8 step's PATH, and verifies resolved paths and versions before the fixture. Do not skip any tests. Rebuilding this unchanged runtime scope separately allows the newer cross-platform package to be accepted before the next graph expansion. No Windows D8, long arithmetic, SDK metadata or Lantern Harbor update pass claimed until actual execution.

#### EI.49 bounded same-APK static JNI dependency graph (source-only)

The next shared-runtime step moves beyond a leaf ARM64 library: the opt-in managed mixed importer retains 1–8 exact canonical direct ARM64 images from one validated APK index. The multi-image path still admits one root DEX and 1–8 same-owner static `(I)I` declarations under the combined 8 MiB selected payload budget. It discovers the unique root exporting all declarations before a single complete DT_NEEDED graph preflight, requiring every supplied image to be reachable; missing, cyclic, disconnected, ambiguous, hook-bearing, unresolved and writable-executable graphs fail closed without choosing host DSOs. The existing plain managed and explicitly named/single-library paths retain their previous behavior. Actual provider creation uses the original exact member bytes and the same strict in-memory graph resolution with no host-symbol relocation fallback, checks mapped root entry identity and retains one driver/session across calls and duplicate load requests. This is not a sandbox or general JNI support.

A new source-only genuine D8/NDK two-DSO Activity fixture exercises shared mutable dependency state: set 5, add 3→8, add 4→12. The changed control changes only dependency bytes, holds the root byte-identical and must suppress the actual guest log while still completing three JNI calls and two load requests through one session. Cold preparation and invalid force updates must refuse with specific diagnostics, preserving previous APK/payload/save bytes; the valid changed dependency reimport keeps the original root and save. Cases include missing/mismatched dependencies, constructor and JNI hook, disconnected/extra DSO, missing root export, ambiguous roots, reciprocal dependencies and a strong unresolved symbol. Both hosted package gates run this before uploading an accepted artifact.

The ten Go High workers' independent source review corrected otherwise divergent host relocation behavior, duplicate-root selection and fixture controls. No new build is triggered by this source checkpoint while EI.48 is running. The narrow graph is not yet compiled or tested; native Windows, repeat Wine on an accepted exact package, broad Android/Java and real Google-service compatibility remain open. Android native app compatibility continues to be judged by independent real app runs, not by a count of recognized API names.

#### EI.49.1 verified EI.48 cross-platform result + exact Wine pin

[Run #94](https://github.com/AH64-dll/armr/actions/runs/53070942247) **all four jobs green**. Windows selected actual Temurin JDK21 java.exe/javac.exe, then the installed ordinary mixed JNI routes and genuinely compiled D8/NDK multi-method Activity ran: 31 steps, three JNI calls, two successful load requests, one native session, one guest marker. The changed add bias completed 22 steps with identical counters and no marker; missing second export refused fresh and forced import with prior payload/save preserved. Both native hosts ran real SDK metadata variants 21/31, 21/21, 1/1 and explicitly refused unresolved target metadata; missing Google Play services remains genuine, not implemented. Actual D8 long math SHA256 `52c9be61d1263468e792fe33fe00c4126cc2a523bd4f67d75f81afef01caa83e` passed both. The original NativeActivity Lantern Harbor actual owned game confirmed app-generated save visits 1→2→3, lane2 and exact v2 APK bytes on Linux (182/185/185 frames) and Windows (179/180/180 frames). Both Signal Garden routes captured actual 1280×720 game frames; Linux virtual audio all 448 PCM markers passed. This is hosted Windows/Linux, not physical Windows laptop, real speakers, signed commercial game or Google services coverage.

Exact accepted EI.48 commit `42b27c86ced112f372879a5549d0bbacefd7558e` archives independently checksum-verified: Linux 73,901,597 bytes SHA256 `5d2640d462de2e9b51bb4f1533fd0978219dc9c211cda649f65e98da5df723d9`, 207 entries; Windows 11,567,256 bytes SHA256 `7c4ac496c56f6a6fe2553e82fa41afb176f9dc5f3dca942b0fa74170d6b686ff`, 280 entries. The exact Windows archive is pinned for a separate Wine rehearsal; no rebuilding or modifying that archive, no compile-checkpoint change. In addition to managed and native game checks, the new Wine harness exercises the ordinary installed mixed real guest fixture, changes only its ARM64 ELF on a valid update, requires the resulting genuine negative control and save preservation, and refuses malformed ELF without corrupting the updated payload/save. This new Wine run is pending; EI.49 multi-DSO source has still not compiled.

#### EI.50 standard signed DEX integer/long division and remainder (source)

The same ten Go High logical slots continued with their existing session IDs; nine returned reviewed results and the independent graph-review slot exceeded a bounded local deadline without a completion/cost receipt. Coordinator re-reviewed the graph, actual fixture and shared linker before integration. Add exactly standard signed int div/rem (23x, /2addr, lit8, lit16) and long div/rem (23x, /2addr) instruction widths and execution. Both operands and destination frame bounds are validated first; overlapping wide operands are read before writes. Java MIN/-1 wraps, remainder is zero, and zero divisor leaves destination untouched and raises modeled ArithmeticException (a RuntimeException); caught exceptions use the existing handler path and uncaught exceptions fail the launch. No floating-point forms, exception-message strings or Android-specific bypass added.

New genuine Java/D8 Activity uses actual own manifest version 41 to derive signed operands and computed zero; checks positive/negative and MIN/-1 int/long results, exact ArithmeticException and superclass catches, and a second real uncaught control must return explicit ArithmeticException without a successful finish or log. Both staged host gates compile it using official SDK/D8. Symbolic instruction tests cover every new format with malformed operand and division-zero controls. Source reviewed; real compiler-produced opcode coverage and runtime not claimed until the build runs.

Linux performance remain evidence-driven: existing direct guest-memory path has real paired workload improvement and asset-index CPU measurements. The current host-side 16ms sleep also affects worker-mode polling, but no evidence yet shows it gates guest presentation rather than just scheduling. The Go performance review rejected unconditional removal; next diagnostic should fix the same actual guest presentation target/count, alternate baseline vs one opt-in diagnostic pacing change, record host CPU and sleep totals/present distribution, and verify identical capture/shutdown/mode. No production pacing change in this checkpoint. AAudio Wait/close polling was re-read; no conclusive contract failure or actual hardware timestamp source, so no fake timestamp or STOP change.

Request one batched Linux/Windows hosted build for EI.49 graph plus EI.50 arithmetic beyond accepted EI.48. Preserve the exact EI.48 archives and separate Wine gate. Independent publisher-game and general Android service compatibility remain unmet.

#### EI.50.1 early verified diagnostics (source correction, no duplicate build)

The EI.50 #95 Ubuntu Rust job reported exact E0425 in two new graph-bound unit test assertions: the child test module explicitly imports parent items but omitted `OWNED_STATIC_JINT_MAX_LIBRARIES`. Add that import only; no test or bound removed. Native jobs are still executing the previous exact commit, whose non-test graph implementation is unchanged by this fix. Wait for their results before choosing one batched retry.

[EI.48 exact Wine run #3, attempt 1](https://github.com/AH64-dll/armr/actions/runs/53072820538) verified the exact ZIP and all 280 inner checksums, real managed and installed mixed JNI normal+altered routes, actual calls, valid update and specific invalid library refusal, harness-owned save retention. Native Signal Garden then failed with exit8 and `callback-cancellation-timeout` after attaching its window, before accepted captured video. The logged Wine SRW warning also appeared in the successful EI.41 Wine rehearsal; source comparison EI.41→EI.48 finds unchanged native host execution source except the added independent Dynarmic shared-library build target. Therefore no causal attribution to the warning or installed mixed DLL is justified. One unchanged failed-job retry with the same exact archive on a fresh free hosted runner is requested; no watchdog or required acceptance threshold changed. Do not call EI.48 Wine-ready until the actual native game/video/clean shutdown gate passes.

#### EI.51 actual compiler-emitted hook proof and distinct Wine diagnostic (source)

[EI.50 #95](https://github.com/AH64-dll/armr/actions/runs/53073243177) completed both native host builds and the earlier actual mixed JNI/managed gates through their previous positive/negative controls. Both stopped at the same new graph constructor negative: missing dependency refused correctly; the supposed constructor APK staged successfully. The negative C++ fixture was `-O2` with a static nonvolatile integer assignment, which can be folded into initialized data rather than a live ELF constructor. Source review confirms the shared linker checks actual relocated DT_INIT/INIT_ARRAY entries and the graph gate checks the linked initializer/finalizer ranges across every module. Do not call this proven optimizer folding until actual compiler output says so. Both Rust test jobs separately failed on a test-only missing constant import, already corrected in EI.50.1.

The corrected source confines a volatile side effect to the constructor variant, compiles the original optimized constructor variant separately, and independently decodes their actual ELF64 AArch64 PT_DYNAMIC records. The corrected fixture must contain a nonzero DT_INIT or a valid nonempty DT_INIT_ARRAY/INIT_ARRAYSZ; print both records. The installed NDK llvm-readelf independently confirms actual root and dependency SONAME/DT_NEEDED, reciprocal dependency cycle, mismatched dependency, strong undefined symbol, real JNI_OnLoad and exact missing/duplicate exports before attempting APK admission. All cold and forced-update refusal diagnostics, positive mutable state, changed-only dependency and prior payload/save assertions remain. If a genuine constructor is admitted, the gate still fails; no production loader or test acceptance relaxed. The actual D8 division/ArithmeticException and new graph positive runtime have not yet run, because #95 stopped first. Retry one batched native Windows/Linux verification alongside both Rust jobs.

[EI.48 exact Wine run #3 attempt 2](https://github.com/AH64-dll/armr/actions/runs/53072820538) again passed exact ZIP/checksums, CLI, real managed and installed mixed guest normal/altered update/refusal/save, then failed native Signal Garden with exit8 at actual WindowRedraw callback wall-clock deadline. The earlier attempt hit the callback-cancellation timeout. The native host watchdog surrounds guest callbacks; owner-mode host Present generally occurs outside that callback, so neither readback, GDI, Wine synchronization warning nor a shader can be declared causal. No unchanged retry. The separate exact artifact diagnostic now selects the runtime's existing documented `ISOMR_GDI_PRESENT=0` alternative, confirms actual active mode, and still requires exit0, >=18 native presentations, actual frame18 at 1280x720 with nonuniform pixels and clean shutdown. All exact artifact/managed/mixed gates unchanged, no watchdog or 120s render budget increase. This is explicitly nondefault Wine guest-framebuffer diagnostic; even success cannot certify visible HWND, default Wine or native Windows hardware. If it fails, collect actual evidence before further attempts.

Go performance review suggests optional stage timing of first presents and callback entry/exit for attribution, but no production pacing change until controlled same-host actual app evidence; the default GDI setting can predate an unrelated callback failure. Keep already measured Linux CPU-path and eligible direct-memory improvements separately labeled. Exact EI.48 remains the accepted native cross-platform pair and is not a final owner release.

#### EI.52 verified EI.51 cross-platform graph + real division; next bounded mixed multi-DEX (source)

[EI.51 #96](https://github.com/AH64-dll/armr/actions/runs/53077675801) **all four jobs green**, with both real native host packages independently verified and retained. Real NDK old constructor control had zero DT_INIT/INIT_ARRAY/size on Linux and Windows; the corrected volatile version had INIT_ARRAY=8960 and size=8. The actual DSO receipts verified real root DT_NEEDED, reciprocal cycle and unknown dependency, strong undefined symbol and JNI hook identities. All ten cold graph negatives and ten forced-update refusals preserved exact previous root/dependency/payload/save bytes. Actual two-DSO D8/NDK Activity ran 31 steps, 3 native calls, 2 successful load requests, one shared native session, one success guest log; changed-only dependency ran 22 steps with same 3/2/1 counts and zero success logs. The real compiler-produced D8 signed division Activity SHA256 `f832d38af756bf939ee267b14ec1237c1b4eecf42b13b49207a3b61656267a2d` passed on both hosts, including typed and RuntimeException catches and actual uncaught negative. SDK own metadata/unavailable Google package and long arithmetic remain green. Actual original Lantern Harbor app-generated save visits1→2→3/lane2 and exact v2 package verified (Linux 183/185/185 frames, Windows 184/186/185 frames); actual game frame18 and Linux virtual 448 PCM markers passed. These are owned end-to-end hosted results, not publisher-game/physical hardware/Google services claims.

Exact accepted EI.51 commit `b817aeafcdecdefc326678baf9582733e7f8933d`: Linux 73,999,558 bytes SHA256 `99d29265dd1249284962fb0bd38d4d8189b9930178d84062d9631cbf738dff03` (207 inner checksums); Windows 11,583,229 bytes SHA256 `9f960c76b285577b2e4c7bb3d9b56c5f4b873ca8276d1a0c562aa75db98c1ff6` (280). Outer artifact digests and exact commit separately verified.

[EI.48 Wine GDI-off diagnostic #4](https://github.com/AH64-dll/armr/actions/runs/53077675823) again passed exact archive integrity, CLI and all actual installed managed/mixed guest update/refusal/save controls, then native exited8 after a deadline in **InputQueueCreated**, not rendering. Log explicitly confirmed ISOMR_GDI_PRESENT active=0. This makes removal of GDI alone insufficient; prior default failures in WindowRedraw/cancellation and this earlier startup timeout do not establish a shader/GPU/readback root cause. No unchanged retries or timeout relaxation. For the next native package add opt-in ARMR_NATIVE_CALLBACK_TRACE=1, tracing only per-callback sequence, module-relative offset, monotonic elapsed and fixed outcomes before/after actual guest call, watchdog expiry before cancellation; off default. Existing actual Signal Garden explicit profile runs confirm no trace when off; generated profile runs must confirm matched successful callbacks plus unchanged actual frame18 capture. Once that exact package is accepted, a new native Wine default diagnostic can collect actual phase timing without changing the 30s callback/3s cancellation threshold or the frame18/clean shutdown requirement. Final exact default Wine acceptance remains open.

Next reusable runtime capability: opt-in automatic mixed admission of 1–4 contiguous exact canonical root DEX entries, existing 4 MiB per DEX, 6 MiB total, 8 MiB selected manifest/DEX/library memory envelope. Preserve the old explicitly named single-DEX route and AUTO singleton behavior; new multi-DEX aggregate packed+plain checks, existing graph rules. Retain exact classes.dex and ordered classes2–4 bytes unchanged in provider/preparation identity checks, merge actual parsed class metadata and validate cross-file hierarchy before opening the same one verified native session. No new native signatures, arbitrary Android classes, host symbol fallback or game-specific profile.

Source-only acceptance fixture compiles Helper and native Activity in separate D8 outputs, independently verifies actual class definitions; D8 Helper alone is changed while Activity and two real NDK DSO bytes remain identical, update/save preserved and success guest marker disappears with all three actual native calls/two loads/one session. Reverse Activity position and add independent compiler-produced unused third/fourth DEX; cold+forced controls missing Helper or manifest Activity, duplicate Helper across real DEX files, gap/case/malformed/five-file cap refuse with cause-specific diagnostic and unchanged payload/save. Existing prior single-DEX and two-DSO tests stay. Both packaged hosts must run these, not just read metadata.

All ten Go High logical slots completed the EI.52 round with zero reported cost; separate diagnostics/review found no proven production pacing, physical audio clock, or Google service implementation patch. Next real Linux timing work should use identical actual app/package/profile/software backend, fixed actual presentations and paired host CPU/elapsed evidence outside capture instrumentation. Do not change intentional frame pacing just to claim FPS. AAudio hardware timestamp remains explicitly unsupported without actual backend clock; virtual PCM is already checked, real speakers later. GMS availability has duplicate offline stubs and existing per-game overrides, neither is a real package/provider. Next honest service gate is an owned real native app proving exact missing-service availability and package/permission errors; only a real explicitly authorized external provider may later satisfy a service, not an invented signature, account or integrity result. Broad Android execution, signed publisher updates, GMS and physical native hardware remain unfinished.

#### EI.52.1 pending exact native Wine callback diagnostic harness (source)

The existing exact-archive Wine harness now accepts an optional strict callback_trace field (off by default, on only for a deliberate diagnostic), and independently verifies matched actual callback sequence/offset/elapsed/outcome when native succeeds. With a failure it prints real begin/end counts and watchdog records, preserves exit failure and the frame18/1280x720/nonuniform/clean-shutdown gate. Off mode must emit no callback traces; default GDI with trace on is explicitly a diagnostic even if it passes, and the final same-archive uninstrumented default Wine test remains required. This is source-only while EI.52 builds; no marker is changed or new Wine run started until an actual accepted trace-enabled Windows artifact exists.

#### EI.52.2 exact accepted EI.52 artifacts and trace-on Wine diagnostic

[EI.52 #97](https://github.com/AH64-dll/armr/actions/runs/53081583938) completed **all four hosted jobs successfully**. Actual D8 definitions verified Helper in classes.dex and native Activity in classes2.dex. Both installed native packages ran the two-library mixed Activity from two DEX in either order, and genuine three/four DEX cases, each reporting 34 executed steps, three native calls, two load requests, one shared session and one guest success log. A changed-only real Helper update produced 26 steps with unchanged native calls/loads/session but zero guest success logs; all seven cold and forced negative controls refused before altering previous APK, DSO or save bytes. Existing one-DEX/two-DSO and genuine signed division tests still passed. Native Signal Garden, using actual ARM64 guest frames on both hosts, captured frame18 at 1280x720; callback tracing was absent in default mode and verified 138 matched successful callbacks on Linux and 77 on Windows in opt-in mode. Actual native Lantern Harbor save/reimport/relaunch visits1→2→3/lane2 verified (Linux182/185/184 frames; Windows183/177/186). Linux audio virtual PCM remains a distinct gate, not proof of physical speakers.

Exact commit `1580fea76e2e56bec7b307a9cb121ec54c3dd962`: Linux archive 74,019,017 bytes SHA256 `6b0cb4a707b1dba0d62daf975ee39d10ff751e2c4e6f8926e6f9be332155c671` (207 inner checksums), Windows 11,590,654 bytes SHA256 `4e86e2d6c4f4901ad51f0013be84a724333e81a699f0f029a46ebdd695a2d3cc` (280 inner checksums); provider outer digests, exact inner BUILD-COMMIT and all receipt entries independently verified. These are accepted development packages, not a complete Android system.

Pin this exact accepted Windows archive for the next Wine diagnostic: default GDI, callback tracing enabled, original 120s render limit and unchanged callback/cancellation watchdog and frame18 acceptance. No rebuild or changed archive. A trace-on success is diagnostic only; the exact same archive must then pass uninstrumented default Wine before native hardware release. No inference of a cause from prior callback timeout. Broad publisher APK execution, signed updates, all Android APIs, actual Play services and final owner hardware remain unverified.

#### EI.52.3 follow-up diagnostic results (no unchanged reruns)

[Exact EI.52 Windows trace-on default-GDI Wine diagnostic](https://github.com/AH64-dll/armr/actions/runs/53083465645) verified the exact archive, all 280 package receipts, Wine 9.0, real CLI/executed managed and mixed guest routes, update/refusal/harness save retention. The ordinary native attempt confirmed GDI actual_active=1 and successful startup callbacks 1–8, followed by a repeated guest callback at module offset 0x555c with 11 matched successful invocations (generations9–19, first 35ms, subsequent0ms). Generation20 at the same offset hit the actual 30,003ms callback watchdog, then cancellation timed out; exit8, no frame18 pass. This localizes the failure after startup and repeated draws, not to a proven specific GLES, input, import or driver. Existing SRW warning also occurred in the earlier successful Wine run. Do not repeat unchanged, do not relax watchdog or frame thresholds. Next source diagnostic should capture the actual in-flight host import or explicitly none at the deadline, with no guest data, no blocking lock on the stalled thread, and off by default.

The exact EI.52 Linux CLI was rerun on all four digest-verified official Mindustry 160.7/160.8 and Luanti 5.18.0/5.18.1 APKs. Both Mindustry variants still refuse native root DEX and exceed the total managed-pilot DEX budget; both Luanti variants preserve case-distinct archive inspection but refuse unsafe host staging and exceed per-member DEX budget. All four refuse before library creation. See [general APK acceptance](GENERAL-APK-ACCEPTANCE.md) for actual DEX byte/declaration counts. No game launch or publisher update passed. The most frequent real Mindustry native primitive group is (J)I; Luanti has many ()V and multi-int calls. A bounded shared typed JNI primitive bridge is useful, without pretending these larger games now launch.

#### EI.53 bounded static integer/long/void JNI bridge, fixed audio quantum, import-stall probe (source)

The next shared runtime bridge accepts only canonical same-Activity static native descriptors whose parameters are I/J and whose result is I/J/V, with a maximum five DEX argument words, existing one-to-eight distinct same-owner declarations and global 16 native-call session budget. The legacy static (I)I exported helpers/driver constructors keep their fixed signature. Exact name+descriptor pairs follow actual DEX declaration, export short/long name lookup, mapped executable identity, same immutable graph, no initializer/unknown import/W+X/synchronization or overload relaxation. Actual DEX invocation checks each compacted argument word, adjacent low/high register slots and Value::Long/WideHigh pair, and exact optional typed result. Native bridge marshals I low32 and J full64 through actual AArch64 GPRs after guest JNIEnv and class handle; V ignores return rather than fabricating a value. No float, boolean, object/ref, instance or arbitrary class/provider claim.

The new genuine D8/NDK fixture is required on both packaged host gates, including unchanged legacy gates. Each positive case executes eight real native declarations and nine calls, including no-arg int/long/void, long-to-int/long/void, long+int-to-long, multiple ints and original (I)I, actual high-bit signed long results and negative int result, and state flowing from void methods into a later native call. A changed-only ELF suppresses the real marker while still finishing and preserving original DEX/manifest/save, an actual absent export and reference signature must refuse both cold and forced update. Real NDK readelf must confirm definitions, including that the missing control lacks the named export. Lightweight local compilation of the Java source using official D8 8.3.37 produced genuine DEX 1,488 bytes SHA256 `450b1b9dcb38b58ed50b635ac9057c445e10b11103dd2a1e01e9e05ba07e4881`; independently decoded all eight native declaration signatures and disassembled actual invoke-static/adjacent wide/move-result-wide forms. Forbidden reference declaration DEX was 1,572 bytes SHA256 `53068acf78ae9e0ab4e104d58e975f161963af4595af409eac6b82edd4f` with nine declarations. On the exact accepted EI.52 Linux CLI, the real positive DEX in an owned diagnostic APK using an inert unrelated leaf ELF refused before staging specifically as "active class has an abstract or native method", exit1 and no library. This is actual prior barrier evidence, not native execution or a claim that EI.53 already passed.

The selected next native Wine diagnostic samples a lock-free, callback-owner-only in-flight import identifier at the existing watchdog's deadline, distinguishing no import and raw syscall from the resolved immutable host import name. This records a sample, not causation; output is bounded with no guest register, pointer, or data. The default stays off; there are no per-import print/flush locks. Callback end reports the actual dispatch count and the real hosted trace-on Signal Garden test requires matched callbacks and nonzero imports. Local standalone C++17 header smoke passed disabled/nested/raw-syscall/secondary-unarmed-thread and cleared-slot behavior; integrated host remains to be built. The next exact accepted Windows package may be pinned for a meaningful diagnostic; no unchanged prior Wine retry, no relaxed watchdog/frame thresholds, and no final default uninstrumented Wine claim.

The AAudio implementation already schedules an actual fixed callback buffer quantum even with no requested callback frames. Return that chosen quantum for callback streams rather than the previous requested zero; explicit size and blocking stream getter unchanged. The [official AAudio contract](https://developer.android.com/ndk/reference/group/audio#AAudioStream_getFramesPerDataCallback) permits the chosen size and describes unspecified as variable. Add a source-level regression that verifies omitted size yields the exact scheduled Work frame count and explicit eight is retained. Extend the real linked ARM64 audio acceptance with an unopened-to-playback third callback stream at 44.1kHz that queries 220 frames and closes without introducing any PCM; existing 448 real PCM markers unchanged. Actual build/guest results pending, physical speakers unverified. No unsupported timestamp or STOP semantic change.

The read-only native route report now gives canonical root DEX member count and compressed/uncompressed indexed bytes without extraction or header execution, and explicitly distinguishes absent real GMS provider from missing-service fallback. No false Google account/service success. Linux performance worker reviewed the actual capture script: frame18 is a capture index, not a fixed-run frame count, and callback trace wall time is not host CPU timing. No speculative production pacing change. Existing measured paired actual Waving Cubes improvement remains separate; next meaningful benchmark needs same actual workload, fixed present count, matching renderer and process CPU measurement before claiming another speedup.

All ten distinct Go logical High sessions returned successful outputs with model metadata exactly opencode-go/deepseek-v4.1-flash/high and zero reported CLI cost; one local 240s command timeout was resumed in the same session and completed, no service-rate-limit evasion; the performance worker also completed the in-flight diagnostic followup in its same session. Independent review corrected patch context, exact compacted DEX test positions, native synchronization flag masks, private metadata field access (already validated in the parser), wrapper allocation cap, actual missing-ELF control, and fixture's signed/wide-void coverage before formatting. No paid fallback, no model tests claimed. One batched native Linux/Windows and both Rust builds now requested, all new source changes provisional until the actual gates pass.
