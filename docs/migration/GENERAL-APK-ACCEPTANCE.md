# General APK and version-update acceptance

Goal: a shared Android runtime, not version-specific profiles. Every stage is
separate. A successful static inventory is not launch, playback, input, save,
upgrade, commercial-game, Google services or physical-device compatibility.

## Authentic input pairs

All four APKs were downloaded directly from the official F-Droid repository
on 31 December 2026 into a disposable private workspace. Android apksigner
verified signature schemes v1, v2 and v3; within each pair the single signer
certificate SHA-256 matches exactly. AndroidManifest and ZIP/ELF observations
below are from the unchanged APK bytes. No APK or extracted code is committed
or included in a runtime package.

| Title / package | Version code | APK SHA-256 |
| --- | ---: | --- |
| [Mindustry](https://f-droid.org/en/packages/io.anuke.mindustry/) 8-fdroid-160.7 / io.anuke.mindustry | 1115 | 64bf33842d8f5495656c44868ea3d11ca5998bf6e36bbb428064dcc58c2e9f44 |
| Mindustry 8-fdroid-160.8 | 1116 | fca4c9d9d2218eb6f9d0a810abb0f8bf66863abcc5362319882e5a7c3cee0290 |
| [Luanti](https://f-droid.org/en/packages/net.minetest.minetest/) 5.18.0 / net.minetest.minetest | 5180000 | 56789725333bed954dae3cc5e8d0ac281a821d962856ce2ade2fe5a12b9f8090 |
| Luanti 5.18.1 | 5180001 | 6244e68e0d40caec7864b852aea1a15b8b43d650a6ea21d2e76b925b4d89dfac |

Mindustry signer: fbd07935ef2e2ada5d918aea62ec25dd7dda7407492c6c3d1582b59b6cb84bed.
Luanti signer: e7d6047c1d75719811b317964a4ab1c0ad3b003bc3b8b3d72925b4d605ca45ee.
Both titles are published for ARM64, ARMv7, x86 and x86-64. Use the ARM64
slice; never substitute desktop binaries or a rebuilt APK to claim gameplay.

## Baseline actual CLI failures

EH Linux source ac578d0ae2870a65c9908d08b2e83edc3afd1d33; the retained
runtime archive and the actual bin/armr checksum were verified before running.
For each unchanged APK, run manifest-apk, inspect-routes, and prepare-native
--trusted-local-apk APK FRESH_LIBRARY. The last command is only preparation,
not launch; there was no successful preparation or new data directory.

* Mindustry: manifest succeeds for 1115 and 1116; launcher
  mindustry.android.AndroidLauncher, Java DEX required. Both libarc.so and
  libarc-freetype.so initially failed ELF load-plan inspection with Program.
  Native preparation refused root DEX. The two ARM64 libraries are each
  byte-identical across these two builds. The DEX method-reference count
  shifted from 57,153 to 57,224 and class definitions from 6,220 to 6,224.
* Luanti: both contain eight additional case-distinct flat resource names,
  for example res/9N.9.png and res/9n.9.png. The archive is validly
  case-sensitive on Android; treating them as the same host filename is
  unsafe. EH reports metadata only, manifest/native preparation refuse the
  archive. Its MainActivity/GameActivity requires Java plus a JNI native
  libluanti.so, including SDL JNI glue. libluanti.so changed between these
  versions; both also ship libc++_shared.so.

## EI.14 source and scoped verification

1. Linker-rounded GNU_RELRO end padding is recognized only when it is
   file-free, terminal, within the last actually covered readable page,
   and no other LOAD is skipped. This follows the [Bionic GNU RELRO
   protection model](https://android.googlesource.com/platform/bionic/+/b648a8a/linker/linker_phdr.cpp):
   the protection envelope is not a new range of accessible image bytes.
   The isolated Rust ELF/memory tests passed 26/26, including exact retained
   RELRO write rejection, no fabricated byte reads and three malformed
   controls. Actual old/new Rust parser runs on all eight native-library
   entries showed the previous four Mindustry failures changed to four
   successful load-plan/dynamic/relocation inventories; Luanti's four
   remained successful. No guest instruction or constructors executed.
2. The read-only package index retains only the canonical manifest,
   resource-table and ARM64 module offsets, checks original bounds and
   CRCs, and never hands case-distinct resource names to host staging.
   The same inspection API accepts the real Luanti manifest and inspects
   its 19.5 MB native module within the new explicit 64 MiB per-module /
   128 MiB total budget. All 16 focused Rust package tests passed.
   A real rebuilt package-library probe read all four exact package IDs and
   versions and inspected all eight native entries. Mindustry reports 30
   and 78 imported symbols; Luanti 164 and 757. Unhandled relocation-type
   lists are empty; symbol resolution and actual loading are not established.
   Host extraction still rejects case aliases, as it must until a safe
   archive-backed resource namespace exists.

## EI.15 JNI linkage foundation

A Rust-native lookup contract now implements the standard [JNI short/long
symbol names and UTF-16 escaping](https://docs.oracle.com/en/java/javase/17/docs/specs/jni/design.html),
including overload parameter descriptors and rejection of ambiguous escapes.
Explicit RegisterNatives takes precedence. Only a caller-supplied committed
guest-class-loader export scope is searched, short before long, and a
selected target needs a current nonzero executable mapping identity.
A stale or invalid registered/exported target is an error, not fallback.
The table must belong to the actual loader; textual class names alone
are not global class identities.

A Rust DEX-declaration probe compared unchanged APK class metadata against
the actual ARM64 dynamic export names:

| APK | Native declarations | Valid JNI name plans | Distinct Java exports matched / present |
| --- | ---: | ---: | ---: |
| Mindustry 1115 | 170 | 170 | 151 / 151 |
| Mindustry 1116 | 176 | 176 | 151 / 151 |
| Luanti 5180000 | 53 | 53 | 53 / 53 |
| Luanti 5180001 | 53 | 53 | 53 / 53 |

An export-name match is not the same as resolving its dependencies, invoking
it, or having the Java implementation for its callers. Mindustry's unmatched
declarations are not fabricated or considered registered. This is a tested
shared JNI-resolution foundation, still to be connected to the combined real
Java Activity plus ARM64 session and argument/reference-lifetime bridge.

## EI.16 exact-case managed resource execution

The latest isolated Rust CLI (built from the tracked EI.15 CLI/dependency
source, strict Clippy passed; no native host) repeated the actual
manifest/inspect-routes/prepare-native/prepare-managed commands on all
four official unchanged APKs. The new manifest and native inventory
succeed; both execution preparation choices still refuse, and none
creates an app library. The separate headless Java route explicitly
refuses each at the 8 MiB *pilot* APK budget. A general mixed runtime must
bound components independently and mount resources instead of simply
increasing this diagnostic route's limits.

As a positive native preparation control, the same CLI imported the
checksum-verified owned Signal Garden APK without a supplied profile,
reported Ready, and reimported that identical APK with a disposable
save marker kept exactly. That is neither a launch nor a version upgrade.

For the managed route, the underlying import already retains base.apk.
Read layouts from exact, resource-table-authorized APK member names
rather than assuming res/layout/ prefixes. Preserve case variants only in
the read-only memory path; no host filename is built from a resource.
Follow local layout reference chains and keep existing bounded size/
count limits; all strict host extraction checks stay unchanged.

Actual controlled execution: the unchanged owned Platform Card APK
(SHA256 184f1d1782bf52b3c9c774d403fc79c432a7aaaa056622daadf120767d6a5aab)
prepared through the default managed CLI and rendered a 640x360 frame.
A disposable **owned** APK variant renamed its compiled
res/layout/arrivals.xml to the equal-length flat res/AAAAAAAAAAAAAAA.xml
in the resource table and ZIP, with a deliberately invalid lowercase
sibling ZIP member. Old CLI refused preparation. New source CLI prepared
the variant from its original archive and executed its managed Activity.
The 640x360 BMP was byte-identical to the untouched control (SHA256
fd1745a75e228bd05a070a45fe45867d5e8aa01f7d951e82216d0e1a5fc0ca7a).
Native/host extraction still explicitly refused that variant. No
publisher APK was edited. Pinned strict Clippy and 17/17 focused package
checks passed; managed runtime remains a bounded pilot.

## Remaining execution acceptance

The actual shared import/Activity/JNI backend is the gate, not a manual
per-game root library or an assumption that JNI methods are safe to fake.
The current DEX-only pilot was explicitly bounded to a few small classes;
none of these mixed APKs has an admitted execution backend.

1. Introduce a package-owned, exact-case resource index over the immutable
   original APK, with checked bounds, CRC/content identity and no ambiguous
   host-path materialization. Make ordinary manifest, resource/asset and
   managed/native admission use the same version-independent package
   identity. Preserve the existing strict host extraction route where
   required; never accept traversal, duplicates, symlinks or unsafe
   overwrites for the sake of compatibility.
2. Extend or reuse a real managed execution backend for Activity startup,
   class loading, System.loadLibrary/JNI_OnLoad and native method dispatch.
   Use the same Android API contracts for both titles. First verify an owned
   mixed Java+ARM64 APK using the normal installed-package route; then try
   the unmodified Mindustry and Luanti publisher APKs and record the next
   actual missing API. Do not invoke arbitrary exports as a shortcut.
3. On each supported platform, launch the older signed APK without a
   handwritten profile, capture actual rendered gameplay, exercise real
   input and save in a disposable offline library. Upgrade in that same
   library using the newer APK with verified matching package and signer,
   atomically replace the payload while preserving data, and confirm
   working launch, input and save retention. Failed/rejected upgrades
   must leave the previous install and data intact. Preserve rollback
   receipts; do not silently report an update as installed.
4. Repeat on Linux and Windows. Hosted/virtual rendering or audio is not
   physical-device, commercial-game or Google services evidence. Use no
   account, proprietary Google service redistribution, certification or
   integrity circumvention; unsupported services must be reported truthfully.

Current outcome: static identity/native metadata verified, both title pairs
still blocked before ordinary runtime startup. No gameplay or update pass.

### Windows-package rehearsal before owner handoff

In addition to the hosted native Windows gate, exercise the **exact staged
Windows ZIP** using Wine on Linux before sending it to the owner for his
final native Windows test. Record the commit, ZIP SHA-256, Wine version,
prefix architecture, display/graphics driver and audio backend. Verify the
archive manifest, EXE and DLL loading, then use a fresh disposable library
for CLI prepare/import, real app launch, input where available, clean exit,
and a save that persists across reopen. Exercise the visible UI and audio
where the available Wine backend permits; label virtual output explicitly.
Record precise errors and artifacts. If Wine cannot run a step, report it
as blocked, not passed. A Wine-only failure needs comparison with the
hosted Windows runner; a Wine pass is not evidence for Windows drivers,
Victus/RTX performance or physical speakers. Retain the same archive for
the final owner-run native Windows check. This stage has not yet been run.

For the CLI/managed part, run this from the checkout matching the package:

```sh
sh packaging/tools/wine-managed-windows-zip.sh STAGED_ZIP EXPECTED_SHA256
```

It uses
a fresh prefix, the existing package verifier and a source-built app. Its
success alone does not check the native Android, graphics, audio or save gates.

### Opt-in Linux developer runner for bounded mixed Activities (source checkpoint EI.30)

This is separate from normal game import. It is for **trusted, locally owned test APKs** declaring a single static Java `(I)I` method in the Activity and one explicit leaf ARM64 shared library. It does not emulate arbitrary Android framework code, JNI_OnLoad, ELF constructors, multiple libraries, native threads or non-integer method families. Keep the executable next to its matching shared library in a verified package.

    ./owned_mixed_run --trusted-owned-apk ./owned-test.apk armr_arithmetic

The final argument is the application's Android logical library name, not a host library path. The app's actual DEX must request the matching library and its declaration must resolve from the same APK. The optional developer runner prints the observed guest logs, native calls, successful load requests, opened sessions, steps and finish state. A resumed state at the end of this bounded observation is not a live game. The runner itself does not score tag text or require a fixed call count; acceptance asserts those externally for known apps.

For repeatable Linux acceptance, build both the original and alternate fixtures with `fixtures/migration/dex-activity/build_fixture.py --mixed-call --out FRESH_DIR`, adding `--mixed-identity alternate` for the second. This changes package, Activity, Java method, log tag, ELF SONAME, JNI export and Android logical name. Also build the independent control using `--mixed-call --mixed-addend 18`: its manifest and DEX are byte-identical to the original and one ARM64 instruction byte changes. The packaged host must run both correctly named originals, and changing only guest code must change the actual DEX log/call behavior, not its exit status through an unrelated failure.

EI.30 source does not itself establish a successful packaged launch, Windows support or acceptance of the F-Droid apps above.

#### EI.36 source: let a supported single-library APK supply its own library name

For trusted local inputs, the development runner also accepts `./owned_mixed_run --trusted-owned-apk ./owned-test.apk` without a library argument. At EI.32 it indexed one opened archive and required exactly one canonically named direct ARM64 shared library; zero or multiple candidates and anomalous ARM64 casing were refusals (see EI.49 source below for the new bounded graph path). Other ABIs are not selected. Discovery alone never runs native code: the guest must request that same name via its own `System.loadLibrary` call, and the existing declaration, DEX, ARM64 ELF and execution checks still apply. The explicit-name command above remains available. This is still an opt-in, single-library runner, not support for ordinary multiple-library Android games.

The same release should run `python3 tests/migration/auto_mixed_library.py /absolute/path/to/owned_mixed_run` on Linux for both identities, the changed-instruction control, and cold refusals for ambiguous and missing libraries. Do not assume a pass from source.


#### EI.41 and EI.44 hosted packages; actual Wine gate

[EI.41 run 89](https://github.com/AH64-dll/armr/actions/runs/53060285540) and [EI.44 run 91](https://github.com/AH64-dll/armr/actions/runs/53062886268) passed the Rust workspace and native Windows/Linux gates. The ordinary trusted-owned `prepare-managed --trusted-owned-mixed-apk APK LIBRARY` and `run app --trusted-owned-mixed-apk` route ran two actual distinct owned Activity/ARM64 fixtures in the packaged Linux host without a supplied library name. Native Windows ran the owned Signal Garden under both existing/generated profiles with frame-18 1280×720 captures. EI.44 further rejected an exact missing JNI export before staging and preserved original files on refused update. Real Android D8 PackageInfo package/version and missing Google services were observed; no service provider/sign-in claim.

The exact **EI.41 Windows ZIP** SHA-256 `8f92431f891607cfbdb21b7d7515684237a660bdce19a38d69b480d173a3c620` passed [the second hosted Wine rehearsal](https://github.com/AH64-dll/armr/actions/runs/53063799935) under Ubuntu Wine 9.0, Xvfb, ANGLE/D3D11 and llvmpipe. All 279 packaged checksums matched; the actual CLI/owned managed Activity accepted a valid update, preserved a harness-owned save, refused an invalid update, and the exact Windows ARM64 Signal Garden runtime produced 20 presentations, frame 18 at 1280×720 with six colors, and clean shutdown. Audio DLL load observed, playback not proven. The initial two-second software render budget produced only one frame and correctly failed; the repeated 120-second bounded window retained the identical frame-18 and clean-exit criteria. This is **not** equivalent to native Windows/Victus or real audio performance. EI.44 is a newer accepted pair but has not independently passed Wine; repeat this gate on the exact next staged Windows release before owner testing.

EI.46 source expands one selected hook-free library to 1..=8 distinct same-owner static `(I)I` declarations sharing one verified CPU mapping; actual D8/NDK dual-method proof and Windows installed mixed package are required in its hosted gate. It still does not support the Mindustry/Luanti multiple-DSO Java/runtime/import requirements. Next architectural milestone after verified same-map execution: an explicitly bounded same-APK dependency graph using the existing pinned ELF PreparedModules and Driver::load_catalog. Select only the unique root matching the actual declared JNI exports and its exact reachable DT_NEEDED members, with no host path/library fallback; preflight and runtime must share the same graph/hook/import validation. First acceptance is a genuinely compiler-built two-DSO owned JNI application with dependency state observed under one mapping, missing dependency/root export, cycle, forbidden relocation/import and hook negative controls. The publisher games are later independent gates, not a substitute for that proof.


#### EI.47 acceptance update

The actual Linux D8/NDK multi-method application and genuine native Lantern Harbor game update/restore passed in #93, as did SDK identity/default metadata and 64-bit Dalvik operations. The packaged Windows host now actually runs the ordinary installed mixed JNI initial fixtures; later D8 source compilation was blocked by PATH selecting Java8, not a guest execution or DLL failure. EI.48 pins the chosen existing JDK on PATH and keeps all proof gates. Existing Mindustry/Luanti publisher binaries remain unlaunched; the new graph work will require a compiled two-DSO owned dependency proof rather than a per-title workaround.

EI.49 source proposes the next bounded mixed graph diagnostic: the auto route accepts at most eight canonical same-APK ARM64 DSOs and a single root with all exact app-owned static JNI exports, only if all are reachable through checked DT_NEEDED links. Explicitly named and single-library legacy paths remain unchanged. Both packaged hosts must run `python tests/migration/managed_multi_dso_app.py /path/to/armr --d8-classpath /path/to/d8.jar` and prove positive, changed-only dependency, cold refusal and transactional update/save retention controls with a real SDK/NDK-generated two-image Activity. This is a new source checkpoint, not an accepted build or general Android/Java bridge. Do not deliver final Windows until the exact accepted archive is separately rehearsed through Wine; native Windows hardware remains the owner's gate.

[EI.51 #96](https://github.com/AH64-dll/armr/actions/runs/53077675801) accepted both hosted native/runtime pairs, with genuine two-DSO state retention/changed-dependency proof, ten cold and ten forced graph negative controls, and actual D8 Java division/exception behavior. The original constructor control was actually optimized away; the corrected NDK constructor's nonempty init array was independently observed and refused. This does not establish broad Android app compatibility.

EI.52 source extends automatic mixed admission to up to four exact canonical root DEX entries under the existing selected budgets, with complete exact part retention and independently merged native declaration metadata. Real compiler-built two-DSO mixed Activity fixtures must run with its Helper and Activity definitions in separate DEX, reversed placements, third/fourth unused DEX, changed-only Helper update and all negative/transactional controls on both packaged hosts. Named single-DEX and previously accepted leaf/graph tests remain. Native Wine GDI-off diagnostic still failed before rendering; the next accepted exact artifact must exercise opt-in callback timing under normal default GDI, preserving full actual Wine gate rather than assuming GDI caused the watchdog. No publisher-game, real Google provider or final release claim.

### EI.52 actual publisher-pair recheck (1 January 2027)

All four unchanged official F-Droid APKs were downloaded to a fresh private disposable directory, and each matched the original recorded SHA256 above exactly. The independently verified actual EI.52 Linux package `1580fea76e2e56bec7b307a9cb121ec54c3dd962` (run 97, archive SHA256 `6b0cb4a707b1dba0d62daf975ee39d10ff751e2c4e6f8926e6f9be332155c671`) ran manifest-apk, inspect-routes, and prepare-native --trusted-local-apk to a distinct fresh library for all four. Manifest package/version/min21/target36 and ARM64 inventory passed. Both Mindustry variants still refuse native root DEX and exceed the managed pilot's total uncompressed DEX budget. Both Luanti variants still report eight case-distinct resource spellings and refuse unsafe host extraction; managed inspection exceeds the DEX member limit. All four preparations exited 1; none created a library. No publisher game was executed or upgraded.

Independent read-only inspection of each original DEX's actual native declarations (not executing code or loading a library) measured:

| APK | Canonical DEX bytes | Native count | Major static signature groups |
| --- | ---: | ---: | --- |
| Mindustry 1115 | 7,813,124 | 170 | (J)I 43; ()J 10; (J)J 10; ()I 9; (J)V 9; ()V 5 |
| Mindustry 1116 | 7,822,516 | 176 | (J)I 45; ()J 12; (J)J 10; ()I 9; (J)V 9; ()V 5 |
| Luanti 5180000 | 5,936,420 | 53 | ()V 12; ()I 3; (I)V 3; (I)I 2; (II)I 2 |
| Luanti 5180001 | 5,936,432 | 53 | ()V 12; ()I 3; (I)V 3; (I)I 2; (II)I 2 |

This guides a next shared primitive-signature bridge rather than a version profile or a blind execution-budget increase. Reference/object/instance JNI, actual Android/Java class behavior, initialization and external dependency contracts, larger DEX/resource execution and signed transactional updates all remain necessary. No APK or extracted publisher code is distributed.

#### Actual launcher class graph evidence for the next architecture milestone

A separate read-only decode of all four authentic DEX class-definition/declaration tables found identical launch hierarchies across each version pair. Mindustry's `mindustry/android/AndroidLauncher` extends `arc/backend/android/AndroidApplication` in a different package, then Android Activity. The launcher has 1 static field, 3 instance fields, 14 declared methods and zero native declarations; the framework base has 1 static field, 15 instance fields, 51 declared methods, a real class initializer and zero native declarations. Luanti's `net/minetest/minetest/MainActivity` extends actual APK-supplied AndroidX AppCompatActivity → FragmentActivity → activity/ComponentActivity → core/app/ComponentActivity → Android Activity. These five classes declare 10/52/38/66/13 methods respectively, numerous instance/static fields, and zero native declarations in those launch classes. This is declaration metadata only, no code execution.

EI.53's bounded same-owner primitive mixed route is a useful ABI foundation, not sufficient for either publisher game. Generic cross-package class loading/inheritance, ordinary class and instance state, class initialization, and exact JNI binding to the actual native-declaring class identity outside the launch Activity must come next. Multiple separately requested native roots, their real dependency/runtime APIs, reference and instance JNI, and safe archive-backed resources are necessary rather than game-name exceptions. Do not merely increase DEX byte caps or claim support from an export-name match.

#### EI.56 bounded class state / initializer milestone

EI.55 native package accepted inherited zero-default I/J slots across a real cross-package forwarding base, preserving root shadow slots and refusing side effects/unsupported base state. EI.56 source now proves actual package-owned primitive static values and executed primitive-only class initialization within the Activity and bounded same-package utilities. Ordinary local Rust CLI compiled/ran a genuine D8 source app twice with six actual encoded primitive types, independent static and instance values, real clinit effect and once-only/reset checks, plus four actual malformed/side-effecting negative controls; both full native packaged hosts must still pass these. The exact class owner, declared scope and original DEX bytes are preserved. This is not arbitrary Java class loading or publisher app execution. The next generic gate is accessible cross-package deeper inheritance and nontrivial base initialization across DEX parts, followed by independent library roots with exact class-loader/JNI/dependency scope and archive-backed resources. Mindustry/Luanti publisher binaries remain unlaunched; do not claim GMS, commercial FPS, Windows hardware or full compatibility. Existing exact-release Wine gate remains mandatory: latest accepted EI.55 trace failed after guest return, so new source changes watch synchronization and phase receipts rather than repeating identical attempt or relaxing deadlines.

#### EI.57 superclass initialization / measured checked-memory source milestone

EI.56.1 native Windows UTF-8 fixture correction passed both hosted native packages: actual primitive statics twice and four refusals, prior mixed native JNI/DEX/DSO checks, native callback owner-ready timings and Lantern Harbor save/update. New EI.57 current local Rust CLI proves a real cross-package immediate base with primitive static initialization before root initialization, protected already-initialized base read, exact declaration slot shadow, long/static/instance values and fresh restart across both actual D8 split placements, two explicit negatives before library staging; deeper arbitrary constructors/helpers/classes still unsupported. Both full native packages must reproduce all gates. Actual EI.56 Linux same app separate callback attribution shows millions of extra heap callbacks per checked render frame; new fused checked callback ABI retains the original protection/RELRO/lifetime/zero/cache fallback, same-binary legacy toggle, exact parity tests, and requires new actual paired timing before any performance claim. The two unmodified F-Droid title/version pairs remain unlaunched: upcoming reusable route is archive-backed exact-case native resources using the existing asset index plus real shared independent library roots and Android class/instance behavior, not larger caps, fake service or per-game profile. Keep exact required Wine and owner final hardware gate distinct.

#### EI.58 exact-case native assets / performance decision

EI.57 accepted both native packaged hosts with actual cross-package superclass initialization and both checked callback routes. The controlled same-binary Linux Waving Cubes fused candidate had no checked-path benefit and slower direct-path samples; restore legacy default rather than claim improved game FPS. EI.56.1 exact uninstrumented default-GDI Wine gate passed on Wine9.0 with 6952 frames and clean shutdown; an eventual distinct release archive still needs its own exact Wine run.

EI.58 supports an alternate verified **native-only** APK path for actual canonical case-distinct ASCII asset filenames and flat res/ aliases. It never extracts those names as host paths. Private numbered backing and exact-name metadata, bounded CRC/size verification, no shadow/fallback on missing or corrupt indexed entry, exact directory/name checks. Ordinary stage-apk still refuses aliases, and no profile-specific workaround is added. Required genuine NDK Signal Garden variant launches through default prepare-native, reads/compares separate case spellings, seek/buffer/list, stored descriptors retaining distinct independent read-only bytes, compressed FD refusal and eight wrong-case misses, then renders the actual game. Both packaged hosts must pass the unchanged normal gates plus this variant; duplicate/member/traversal/reserved/implicit-dir aliases remain refusals and exact source/byte checks mandatory. The existing publisher Mindustry/Luanti release pairs still are **not launched**; mixed DEX/nontrivial class hierarchy, independent DSO roots, applicable general Android APIs/legitimate services and native hardware audio/performance remain separate work. No generic POSIX asset path or broad GMS support yet.

#### EI.59 independent native roots

EI.58 native exact-case resource guest gates passed Linux and Windows, and original publisher pairs rechecked their exact hashes. Luanti native preflight now reaches root DEX refusal rather than unsafe-case extraction. DEX metadata limits and actual class/runtime gaps remain for both titles; no publisher app/session was launched. EI.59 narrow owned mixed two-root route uses one mapped shared graph after both actual load requests, strict per-declaration exact physical JNI export and per-module DT_NEEDED scopes, old one-root behavior unchanged. Local actual D8 + Rust-built ARM64 guest proof with exact prior native JIT passes shared state/restart/update/reverse duplicate loads, six cold+forced structural negatives, early/wrong/partial/no-call runtime refusals. Both hosted native packages must pass real NDK variant and all prior gates. Next acceptance should exercise real base constructor and inherited app-owned helper/virtual method bodies across DEX parts, not widen byte caps alone. Legitimate optional services, available provider, broader Java/Android functionality and actual signed publisher title launch/update remain unresolved.

### EI.60 immediate base constructor, exact instance dispatch, and transactional admission
EI.59 #106 accepted both hosted native pairs, with actual two-root/one shared DSO state and update/refusal receipts. New EI.60 source adds real immediate cross-package base primitive constructor execution and exact owner, private, virtual and super helper dispatch. Both packaged hosts must execute real `inherited_activity_app.py` two-DEX fixture in normal/reverse order, fresh restart, changed constructor update, and three cold/forced refusals (framework override, private invoke changed to virtual, base platform constructor changed to virtual), checking prior payload and saves byte-identically. Actual local D8 run passed after correcting previously inconsistent forced-update instruction validation. Retain old inheritance, static-init, multi-DEX, mixed and native graph gates. Add focused real NDK malformed PCM_EX probe to both packaged hosts and retain original native fixture. These are only bounded original fixtures, not full Android class verification, broader publisher-game compatibility, physical sound or certified Google services; larger/deeper framework roots, instance/reference/Java behavior and real legitimate provider integration remain. No cap increase or new game profile.

### EI.61 checked-path performance candidate and next shared class goal
EI.60 #107 accepted both real native packages, cross-package D8 constructor/dispatch/update/refusal and actual two malformed OpenSL descriptor refusals. New EI.61 source introduces separate opt-in checked permission-range cache ABI (legacy 40-byte ABI remains), both hosted packages must exercise real secondary-way callbacks in Signal Garden and preserve previous correctness gates. New exact accepted Linux package then must run the documented serial same-binary Waving Cubes paired measurement, with separate diagnostic capacity/secondary-hit receipts. Do not change default unless measured useful; no commercial or device performance claim. Next shared Android step is an exact ordered class family (root, deeper app superclass chain, terminal Activity), consumed under unchanged aggregate limits and tested on real compiler-generated multi-layer D8, followed by reference/instance JNI and reachable-code execution. The publisher Mindustry/Luanti pair remains unexecuted; actual optional legitimate Google provider and Windows hardware acceptance remain open.

### EI.62 deeper shared class family; measured cache outcome
EI.61 #108 accepted both native packages, including actual experimental checked-cache secondary-way guest receipts. The full exact-linux-package serial Waving Cubes comparison showed forced-checked regression (median17→15 frames and +14.3% paired CPU/frame), while two direct guard pairs were favorable (25.5→30.5 frames, -16.2% CPU/frame). Keep legacy default; separate diagnostic counters do not establish game speed. See [all-attempt report](measurements/linux-waving-cubes-EI61-cache-paired.json).

EI.62 local source runs a real three-class cross-package/three-DEX Activity with exact nontrivial constructors, superclass initialization, owner/slot shadows, virtual/private and inherited symbolic super dispatch, both normal/reversed actual DEX layouts, fresh launches and actual changed grandparent constructor update. Five true malformed/forbidden controls must refuse cold and forced update while retaining prior APK/save; valid changed code executes and preserves Unicode save. Both native hosted packages must run new D8 gate plus prior gates. No budget increase, external class loader, invented API success, or unsupported Java reference field admitted. Next generic architecture should prove lazy reachable executable declarations and typed ordinary app-object/instance/native reference identity across APK-owned classes; larger actual publisher launcher requirements remain open. Neither signed Mindustry nor Luanti pair is executed, and actual GMS, physical audio/performance, final exact release Wine and owner's Windows hardware testing remain unverified.

### EI.63 direct managed reachable executable selection; strict legacy routes
EI.62 #109 accepted both native packages and actual seven three-layer D8 launches/five transactional negative controls. EI.63 source admits a real managed-only direct Activity previously refused by EI.62 because 89 root and 44 utility method declarations exceeded the old per-class executable cap: actual source D8 contains 80+40 dead methods, dormant native and loadLibrary/object code, and untouched dormant field classes. Exact root lifecycle/constructors/all external instance entry declarations and reachable-call/field/class-init closure yields seven real checked bodies, not higher class/method/slot/metadata limits. Actual local launch/relaunch/reversed three DEX and update all passed; ten exact cold/forced refusals retain payload/save including actual wrong host argument count and unsupported load in an untaken selected branch. Family/mixed native paths remain eager, old owned mixed and family gates locally green. Require new both-host full packages and real D8 gate, no publisher game or native provider success. Next bounded typed ordinary app-object allocation/identity, reference fields, instance calls and exact JNI handles must prove separate app object/receiver identity, legal initialization, null/wrong-class/incorrect dispatch refusals, then independently expand reference-heavy runtime; no cap increase, fake service or per-game profile workaround. Exact final Windows Wine/owner hardware remain separate.

Separate actual Linux source package-admission timing on genuine small D8 accepted by both EI.62 and EI.63: exact original 44-step guest behavior, checked bodies20→7. Same-binary paired 256-call samples found median wall93.463→73.147us/call, 11/12 improved, median paired ratio0.812948. Both pilot/confirmatory raw outcomes retained; no game FPS or device claim. Repeat narrow measurement on Linux CI; native checked cache stays legacy.

### EI.64 first bounded typed ordinary app-object route

EI.63 #110 accepted both native packages, actual seven reachable D8 bodies and ten transaction refusal controls; hosted narrow Linux admission improvement 16.7% median paired wall, 12/12 samples (not game FPS). EI.64 extends only managed-only direct Activity with exact selected same-package final direct-Object classes, real per-allocation identity, bounded unique heap, separate exact primitive fields, once-only exact parent constructor and class initialization, exact private/virtual typed nullable ref arguments/results, move/alias/equality and actual null/wrong-class exception behavior. No app-family or mixed native route widening, no arbitrary Java object graph or reference fields, no DEX/call/slot cap increase. Both native packages must run actual three-DEX object_identity_app.py, normal/reverse, fresh state and exact changed constructor update retaining original Unicode save, structural cold/forced refusals and isolated dynamic wrong class/argument/result/init/heap refusal controls (no static verifier claim for dynamic runtime controls). Existing all native gates remain. Next prove real NDK-compiled instance JNI receiver/alias/nullable return using exact mapped ELF, authenticated per-launch identity and existing VM native local-boundary lifetime; no fake provider or native success. Signed publisher APKs, reference-heavy runtime, actual legitimate service integration, physical hardware and exact eventual release Wine remain unresolved.

### EI.65 bounded real instance/reference JNI bridge

EI.64 #111 accepted both packaged native hosts including actual ordinary object identity/constructor/ref/cast checks and update/refusal proof. EI.65 extends a separate trusted-owned mixed subset: selected exact initialized final direct-Object class, one standalone admitted hook-free ARM64 ELF, exact same-owner `(Lowner;I)I` / `(Lowner;I)Lowner;` instance declaration, no static mixing or old mixed ABI widening. Opaque managed identity is host-only, re-localized inside each actual Rust VM JNI native floor; exact native call registers use real mapped guest JNIEnv and actual receiver/reference argument/jint. Same-object and distinct input comparison, GetObjectClass/IsInstanceOf, actual NewLocalRef with nested frame promotion, nullable result, and return validation before cleanup. Global and array retention fail at the VM even if a future caller bypassed the scoped JNIEnv whitelist; no split field store or arbitrary reference graph. No capacity increase and no assertion that this trusted-owned execution is a security sandbox.

Require both exact packaged native hosts to run `tests/migration/owned_instance_jni_app.py`: actual D8 and NDK, 5 real launches (two original and three v2), 7 actual ARM64 calls and 32 real JNI dispatches each, v2 code changes in DEX and DSO, save retention and entire installed payload byte identity on refusal. Four structural cold plus eight forced refusals against prior and v2 library (missing/wrong-owner export, wrong opcode, wrong declaration), eight isolated runtime-only native scope/return/owner failures; final successful v2 relaunch after isolated failures. Local proof already exercises exact former package refusal versus working new source; hosted native build acceptance remains required. Keep native/commercial/publisher/Google claims separate. Next concrete cross-class generalization: bounded reference fields in the real managed heap, with JNI Get/SetField routed through that same authoritative store; real compiler-generated ownership/alias/null/cast/write/refusal checks across independently written DEX classes. Signed Mindustry/Luanti pair remain blocked earlier by DEX envelopes and reference-heavy framework paths—do not raise caps, use trusted-owned flags for those publisher files, or claim any title success. Preserve prior native audio/performance gates and exact future release Wine + actual hardware.

### EI.66 shared typed managed and JNI field data

EI.65 #112 passed both native packaged hosts on exact same-owner instance JNI, and retained both exact verified native archives. EI.66 extends selected ordinary object layouts with nullable exact cross-class/self reference fields among actually allocated final same-package direct-Object classes only. DEX and scoped native Get/Set use one authoritative checked launch heap (not a duplicate VM field store). Primitive I/J/Z/B/C/S and reference fields preserve exact width, class, alias, cycle, null and receiver state. Final writes restricted to exact managed constructor; native writes final, wrong field kind/class/target, static/float/double/unadmitted reference fields and non-current member or object identities fail. Generation-branded host tokens, real VM-floor JNI locals, unique session jfieldIDs and metadata-derived C string bounds, no increased allocation/DEX/call limits; field-derived refs exposed only within actual native call.

Require both packaged native hosts to execute `owned_shared_fields_app.py` real D8+NDK: 4 checked actual launches (103/103 original,107/107 updated steps locally), 3 native invocations and exactly 65 real JNI slot dispatches each; six primitive widths both directions, same/cross-class refs, cycles, nullable/aliased and field-derived third-object result, Java-visible native mutation, native reads subsequent Java write with stable field ID. v2 changes layout/native code and keeps Unicode save. Four cold/eight forced structural refusals and eleven isolated actual runtime wrong-kind/owner/target/final/invalid-member/signature/static/return/null/boolean failures with unchanged payload/save and clean v2 relaunch. Prior instance JNI, native static primitive, managed object and reachable gates remain; the formerly unsupported valid reference/field operations are now tested positively, with actual unsupported platform Object and nonexistent field negative controls retained. No static refs, general Java arrays/GC, inheritance, external frameworks or full publisher game support claimed; exact signed Mindustry/Luanti pairs still unlaunched. Prior audio/performance gates, legitimate services, exact final Wine and Victus hardware checks remain separate.

### EI.67 typed managed array and reference static graph

EI.66 #113 all four hosted gates green; both exact archived native packages retained. The new bounded direct managed route admits one-dimensional arrays of exact actually allocated ordinary classes, with one identity/cell budget shared by objects/arrays. Null default, exact typed reads/writes, bounds and readiness, distinct/aliased identity; dynamic faults leave pre-fault cells unmodified. Arrays themselves are not yet JNI/local-ref, field type, argument, return or GC-enabled values. Static reference declarations use exact existing slots, encoded null only, class initialization once before active use, own initializer can construct verified ordinary objects and store only initialized refs. Final write only during exact initializer, failure latched. Scoped JNI GetStaticFieldID/GetStaticObjectField/SetStaticObjectField require exact exposed initialized class and current-floor local, same static storage and ready object checks; static tokens cannot alias instance tokens or another launch. Other static kinds and array JNI, general reflection or arbitrary class loading remain unsupported.

Require actual `tests/migration/owned_static_graph_app.py` through both packaged hosts, using D8 + NDK and checking the real selected opcodes/symbols: four original/update launches, 105/105 and 110/110 local DEX instructions, 3 actual native calls and exactly 21 JNI dispatches, array identity/default null/values, class initializer constructed final fixed object, actual native static reference get/set and field-derived third object whose mutation is visible in managed array, stable token and subsequent null verified. Four cold + eight forced refusals prior/v2 and fourteen isolated runtime failures; Unicode save retained, previous legitimate native/managed fixtures still required. Actual authorized third-party game admission remains separate: signed Mindustry/Luanti still blocked earlier, no trusted-owned flags for publisher APKs and no arbitrary budget increase. No commercial FPS, physical sound, GMS provider or hardware proof inferred. Keep final exact uninstrumented default-GDI Wine gate and separate Victus test.

### EI.68 authoritative managed/JNI reference array fields and elements

EI.67 #114 passed both packaged hosts and both exact archives are retained. Exact one-dimensional ordinary object-array instance fields now have separate component-typed metadata and nullable array identities; the same per-launch ordinary heap and unchanged 32-object/1024-cell budget serve DEX and native. Actual scoped JNI Get/SetObjectField and GetArrayLength/GetObjectArrayElement/SetObjectArrayElement share exact validated fields and elements, real native-floor identity-only array locals (no VM storage mirror), signed bounds, exact ready components, stable per-launch field IDs, no invalid-write mutation or native local escape. Native faults abort the call, not a general catchable JNI exception implementation. Static arrays, native NewObjectArray/global retention, nested/platform fields, arbitrary covariance, method-array ABI and GC still fail.

Require `owned_array_jni_app.py` D8+NDK actual both packaged hosts: exact 114/114/118/118 local instruction counts, 3 native/89 JNI calls each, Node[]/Token[] fields, identity and class aliases, third-element-derived object return, JNI mutations read by Java and subsequent managed writes seen by native, changed v2 layout/native and preserved Unicode save. Five cold + ten forced structural and sixteen isolated native dynamic refusals, unchanged payload/save and valid relaunch. Previous array/static/instance/native and audio gates remain. Next measured engineering checkpoint targets actual signed publisher metadata/admission root hierarchy with bounded lazy/sparse source-local linking, rather than increasing arbitrary envelope caps or adding title profiles. No commercial launch, hardware FPS/audio, legitimate Google provider or final exact Wine success claimed here.

## EI.69: actual publisher DEX structure, not a launch

The original four F-Droid downloads were recovered from the official repository
and independently rehashed against the previously verified v1/v2/v3 signature
receipts above. The exact EI.68 packaged CLI's `inspect-routes` still refuses
Mindustry at the managed total uncompressed budget and Luanti at the managed
member diagnostic bound. EI.69 adds a **read-only** `inspect-dex-admission APK`
command, using the existing independently bounded metadata envelope, canonical
ZIP member index, same file handle, CRC-checked extraction into memory, strict
DEX declaration/map validation and source-local lookup. No app staging, native
library loading, execution or signature validation happens in that command.
Literal MAIN/LAUNCHER candidates are diagnostic only (including an explicitly
named foreign Java package and exact alias target); the existing strict
manifest/root/component acceptance remains independent and unchanged.

| Original version | Exact DEX inventories | Actual source-linked launcher probe |
| --- | --- | --- |
| Mindustry 1115 | 7,813,124 bytes; 6,220 classes; 57,153 method IDs | `mindustry/android/AndroidLauncher` 7-word constructor; `onCreate` stops at unsupported opcode 0x1c; direct parent `arc/backend/android/AndroidApplication` 41-word constructor; layout refuses unsupported Activity field descriptor |
| Mindustry 1116 | 7,822,516 bytes; 6,224 classes; 57,224 method IDs | Same actual hierarchy/opcode/field blocker; existing manifest package policy refuses launcher outside application package |
| Luanti 5180000 | 5,936,420 bytes; 4,559 classes; 41,433 method IDs | `net/minetest/minetest/MainActivity` 11-word constructor and 73-word onCreate link only; AndroidX AppCompatActivity → FragmentActivity → activity.ComponentActivity → core.app.ComponentActivity → Activity; 21 reserved-platform declarations still refuse execution |
| Luanti 5180001 | 5,936,432 bytes; 4,559 classes; 41,433 method IDs | Same five-layer chain and refusal; existing manifest component/provider policy and eight exact-case additional resource spellings remain |

Each read-only index reports **zero global linked operand entries at indexing**;
chosen bodies alone resolve exact local IDs. Each partial probe uses its own
pools, reports incomplete linkage explicitly and never supplies a fake body.
The debug CLI process spent about 1.0–1.6 s and 36–45 MiB peak RSS per original
APK on this local host; these are actual deeper diagnostic costs, not an
improvement over EI.68's short-circuit refusals or a game speed benchmark.
The executable import limits remain separate. Neither publisher title has
launched or made a save; the update gate, broad AndroidX/API support, legitimate
GMS, physical audio and native user-device verification remain OPEN. Never
admit reserved platform definitions as executable substitutes. Investigate the
exact field/type/hierarchy and opcode semantics, independent of publisher name,
then make generic licensed/platform classloader and component distinctions.

An owned D8 fixture independently crosses the former 2,048-class/16,384-method
whole-pool limitation within the existing 4/6 MiB import byte envelope:
2,054 classes, 18,599 file-local method IDs, 35,044 strings, four actual DEX
members, 1,410,140/1,410,152 bytes v1/v2. Exact EI.68 refused both routes;
EI.69 selects seven executable bodies and links 12 method IDs, two field IDs
and four strings. Actual local v1 and twice v2 launches each ran 44 instructions
and finished/destroyed, saved original Unicode bytes across exact replacement,
and refused cold and forced duplicate definitions, reserved dormant class and
malformed selected call, preserving original archive and save bytes.

## EI.70: exact class identity and real reference/hierarchy blockers

The two original Mindustry and two Luanti APKs were again obtained from F-Droid
and byte-for-byte SHA-256 matched the previously signature-v1/v2/v3-verified
receipts. No APK bytes, APK-derived executable code, private saves or extracts
were sent to a model or committed. The actual source-link probe now decodes
Mindustry's `const-class` instruction at the genuine launcher, proving the
exact `Lmindustry/game/EventType$ClientLoadEvent;` declaration. The next
unsupported decoded opcode is 0x72 (invoke-interface); no call is fabricated.
The Activity's exact declared reference fields (FileChooserDialog and Runnable)
can now be represented as bounded typed instance storage, without creating or
calling an unmodeled object. The full layout probe consequently advances from
the prior unsupported root field descriptor to the real base-family refusal:
`arc/backend/android/AndroidApplication` has 51 declared methods and one
interface. This is not complete AndroidApplication/graphics/library support.

The real original launcher also has `android:launchMode` typed integer 2
(singleTask), one MAIN/LAUNCHER filter and three VIEW filters. The stricter
foreign Java class candidate gate refuses its unmodeled launch/intent policy.
The new generic route supports a straightforward exact fully qualified Java
launcher defined inside the same APK DEX, independently of manifest package
ID, not arbitrary foreign packages or component execution. Same APK original
DEX declaration, literal exported enabled launcher policy, existing exact
namespace rules, and actual verified class/family/body remain mandatory.

All 21 actual reserved Luanti declarations are under `android/support/v4/`,
including INotificationSideChannel, parcelizers and IResultReceiver families.
The diagnostic lists their exact bounded class-name inventory separately from
AndroidX and classifies legacy-support spellings as candidates, **not** proof
of boot or app classloader ownership; runtime namespace policy still refuses
every such definition. Both Luanti versions still need genuine boot-vs-app
classloader resolution, AndroidX Activity family, component factory, exported
second GameActivity, UnzipService, FileProvider, DocumentsProvider and
InitializationProvider semantics, and a broader native module/lifecycle route.
No blanket namespace exception, fake component provider, per-title profile
or authorization bypass. The precise launcher policy/inventory and body probes
are read-only; neither title launched or saved/updated. The larger app and
native import envelopes and commercial/hardware/GMS gates remain independent.

### EI.71 exact signed-publisher opcode/receiver blocker progression

Original F-Droid Mindustry 1115/1116 and Luanti 5180000/5180001 were rechecked against the prior retained verified original SHA-256 identities, read-only, no execution/extraction/import. Both real Mindustry launcher onCreate bodies now structurally link all 214 instruction words (35 method, 3 field, 7 type, 9 string operands, 4,683 linked payload bytes), where EI.70 stopped at unsupported 0x72. Actual interface destinations are exact source `arc/Files.absolute(Ljava/lang/String;)Larc/files/Fi;`, `local(Ljava/lang/String;)Larc/files/Fi;`, and `getLocalStoragePath()Ljava/lang/String;`. They are **outside** the initial executed integer/void subset; structural linkage is not runtime typing or execution. AndroidApplication's real source interface `arc/Application` is public abstract (0x601), 24 methods, zero fields, one parent interface, zero coded/default/static bodies. Admission now reports interface/ABI constraints, not generic Activity interface rejection. Actual launcher singleTask + four intent filters (including three VIEW) still refuses; requires real task reuse, intent matching/data and onNewIntent lifecycle. No blanket acceptance of implicit component or fake callback behavior. Both original Luanti versions still have 21 precise legacy support package namespace definitions with unverified boot/app identity, and actual AndroidX ComponentActivity/FragmentActivity/AppCompatActivity interfaces requiring broader parent and reference-valued semantics. Boot/platform namespace guard remains unchanged, no fake provider or signature bypass. Both real signed titles still refused before launching; original archive hashes unchanged; no arbitrary 4/6/8 MiB executable envelope increase or per-title hack.

Next practical publisher-driven slices: exact parent-interface closure and inherited declaration/implementation resolution bounded by actual source graph, typed reference arguments/results and ready identity through ordinary/Activity method dispatch (including exact String and owned references), then actual Android lifecycle/task/VIEW intent reuse and verified boot classloader/app library/package handling. Keep the real source probes and actual D8/NDK app regressions; only a native packaged actual game launch and preserved update/save earns a publisher success. General Android APIs, performance/audio/legitimate GMS, exact final Wine and owner hardware tests remain open.

### EI.72 real source parent-interface and typed-signature blocker progression

Original four retained F-Droid Mindustry/Luanti APK hashes independently reverified. The exact immutable Mindustry launcher body remains 214 linked instruction words and all three actual `arc/Files` interface calls now report `exact_source_interface_reference_shape`, exact declaring owner `arc/Files`, source graph validated and runtime types unverified. No fictitious Fi/path object, String host conversion, provider, or game launch. The real Arc/Application graph (24 abstract declarations, one parent) no longer fails the old pure direct-interface/body-count guard. The next source admission refusal is precise: `arc/backend/android/AndroidApplication.$r8$lambda$APWP-G0qnpinB8KEWJP3JVyMIRA(Larc/ApplicationListener;Ljava/lang/String;)V`, static synthetic access 0x1009, real code body, 51 declared methods and existing eager 16-body ceiling. Work should separate source superclass metadata and exact selected executable methods (including constructor, init, actual callbacks, static and exact virtual/super resolution) with unchanged executable budget before broader typed reference object graphs. This establishes a real blocker, not that the base class is ready. Original launcher singleTask plus three VIEW filters remains unmodeled; no task/intent policy relaxation. Luanti remains reserved-platform-definition refused (21 precise legacy support definitions), with AndroidX and component/boot classloader semantics open. Both real signed titles remain **not launched**; 4/6/8 MiB executable limits unchanged, no per-game hack or certified Google provider claim. Owned actual D8 direct/Activity-family reference graph, 20 declaration selective Wide, exact child-vs-parent receiver, Unicode update and cold/forced/dynamic refusal fixtures supplement the earlier NDK/package gates.

### EI.73 source-indexed superclass declarations, actual constructor blocker

Both unchanged original F-Droid Mindustry APK identities verified. Actual AndroidApplication source receipt: 51 declarations (6 static, 45 instance, one constructor, one initializer, three supported lifecycle declarations); four real R8 static synthetic lambdas retained as declarations, no assumed executable selection. Exact source-selective family route no longer stops on the earlier eager limit or first static synthetic declaration. First real current refusal is `eventListeners Larc/struct/IntMap;` access 0x12 (private final instance reference) in AndroidApplication. Its actual original 41-word constructor structurally links, then allocates and calls `Seq()` three times, stores distinct objects into listeners/runnables/executedRunnables, allocates and calls `IntMap()`, and stores eventListeners. All names and allocation/store/constructor operands come from the two original signed APKs, read-only; no game run or fake object. Need real exact declaring-constructor final writes, ordinary-object allocation/constructor graph and typed reference storage shared with verified heap, before actual app tasks and lifecycle. Unmodeled AndroidApplication onActivityResult, onConfigurationChanged, onWindowFocusChanged, AndroidLauncher onNewIntent/onRequestPermissionsResult and singleTask + VIEW remain explicit policy gaps, not silently skipped. Luanti's exact reserved legacy classloader names still refuse. Owned actual three-DEX fixture with 68 base declarations, selected static/virtual/super and real inherited lifecycle, preserves legacy direct/native budgets and earlier JNI gates. Both genuine titles remain **not launched**; no envelope/cap raise, per-title workaround, uncertified Google integration or final hardware acceptance.

### EI.74 exact Activity final reference writes and actual object construction

Read-only comparison of unchanged original signed F-Droid Mindustry 1115/1116: `dex_sparse_admission` now clears exact private-final `AndroidApplication.eventListeners` modifier and 41-word ancestor constructor structural admission, and stops at actual `AndroidLauncher.onNewIntent(Landroid/content/Intent;)V`. This is advancement of the first checked source refusal, not an executed constructor or launched app. Separate manifest singleTask/additional VIEW filter policy still refuses. The actual `Seq()` delegates to `(ZI)V` and `IntMap()` to `(IF)V`; both are public **nonfinal** direct Object classes with interfaces and large declaration sets. Seq stores `Object[]`/Boolean/cached iterable; IntMap includes `int[]`, `Object[]`, float load factor and transient reference caches. These exact source facts identify the next ordinary constructor/field/array/dispatch work; no fake opaque object, class-specific workaround, arbitrary cap or namespace change. New owned D8 fixture executes actual base constructor with 3+1 exact ready-object allocations across packages, inherited final typed fields, distinct identity, shared alias mutation, exact 3 cold + 3 forced and 4 dynamic refusal controls and reordered v2/save. Native mixed routes/NDK and previous gates required unchanged. Luanti's exact reserved legacy class names still refuse. Need generic task/intent and onNewIntent semantics, then classloader/general managed-native coverage. Neither publisher title has launched; no GMS/real game FPS or final native hardware/Wine claim.

### EI.75 explicit owned same-top Activity and Intent identity

For self-authored owned APKs only, actual direct/family `onNewIntent(Intent)V` can execute in one opt-in local same-top-instance rehearsal, following the documented Activity pause → new intent → resume sequence. Each delivered integer-map Intent has a distinct exact handle; getIntent retains old reference until explicit setIntent, and aliases and Activity state remain real. No implicit app relaunch, external component resolution, manifest policy change, authentication/Google/integrity/DRM or access-control bypass. Exact malformed/unsupported callback/refusal controls and prior tests preserved. This does not satisfy publisher launch modes, filters, component stacks or task affinity. No new publisher tests or launch claims in EI.75; delegated ordinary constructor and array, broader Android and final Wine/hardware gates remain open.

### EI.76 bounded ordinary constructor delegation and typed arrays

Only self-authored managed D8 fixtures: exact same-class integer overload delegation, one verified call site per constructor, immutable selected acyclic chain to exact Object parent, same receiver throughout, outermost ready publication and existing authoritative typed arrays. Local original/reordered update executes two distinct Shelf objects, exact typed Node[] and Token[] final references, independent array identities and shared alias mutation, primitive int[] indexing, and exact ordered lifecycle. Cyclic/wrong-receiver cold/forced, wrong exact array component, negative size and bounds failures preserve payload/save. Keep native/mixed existing ABI, class admission, object/array budgets, unsupported authentication/integrity/licensing/DRM/access-control behavior unchanged. No external publisher APK or launch claim. Remaining ordinary app support must be implemented and proved with owned apps; wider object inheritance, constructor signatures, general Android APIs, sound/performance and genuine legitimate service support remain separate, as do exact Wine and owner hardware.

### EI.77 bounded ordinary constructor composition

Self-authored Android apps may allocate real distinct exact admitted ordinary child objects after the exact parent or same-class delegation, followed only by a verified paired integer constructor and completed Ready child identity before publication. Preserve the authoritative typed fields/arrays, final writes and exact class state, existing object/array/depth/execution limits and native/mixed restrictions. Actual D8 Desk -> two Tray -> four Node objects plus one distinct Node after outer delegation; exact aliases, independent array state, original/reordered v2, five cold+forced structural and one isolated runtime typed-field failure all proved locally. Existing packaged NDK regression tests remain mandatory. No publisher execution, external authentication/integrity/licensing/DRM/access policy work, platform class expansion, general inheritance or final Wine/owner hardware claim.

### EI.78 bounded one-layer ordinary inherited state

Self-authored managed-only D8 fixture now exercises ordinary final leaves sharing an exact abstract same-package direct-Object base with primitive instance fields and constructors; no base allocation, base-typed reference/array ABI, covariance, inherited virtual/interface calls, deeper hierarchy, unsupported platform or native/mixed class expansion. Exact direct-super/same-class constructor witness, terminal parent-ready and outermost concrete publication; one identity and typed base-plus-leaf cell storage, declared final writes/hidden slots and exact symbolic receiver validation. Actual author-created two sibling classes, leaf child composition, exact leaf and Node[] aliases, original/reordered v2 save, five cold+forced structural and two isolated runtime refusal controls. Existing actual native/NDK mixed regressions remain required. No publisher app, authentication/integrity/licensing/DRM/access policy work or final Wine/owner hardware claim.

### EI.79 bounded ordinary scalar base reference assignability

Only actual self-authored D8 ordinary managed apps: scalar declared reference type may be exact ready concrete leaf or its already-pinned one abstract app base, preserving object identity in ordinary and Activity instance fields and managed nonconstructor arguments/results. Actual base/concrete instanceof, downcast/sibling exception/null, mutable base field and independent concrete array. Existing exact native/mixed signatures, base allocation/ref-array/static refusals, base constructor signatures, base primitive-only storage and non-final/virtual/interface hierarchy restrictions unchanged. Local four real original/reordered v2 launches, 3 cold/3 forced and 4 isolated runtime transactional negative controls, exact save bytes. New required hosted package steps and existing D8/NDK/PCM tests. No publisher, authorization/integrity/licensing/DRM/access-policy work or final Wine/owner hardware claim.

### EI.80 bounded ordinary inherited virtual method dispatch

Self-authored Android apps only: exact existing one-layer ordinary abstract base/final leaf classes with bounded public concrete int/void methods. Original symbolic base or leaf resolves the exact declaration and the real Ready leaf selects the same-signature override or inherited implementation, on the same object and shared field storage. Actual D8 four-part original/reordered update, null catch, ordered destroy, four cold/four forced and two isolated runtime negative controls retain exact save/payload. Source-linked selection remains bounded by actual allocated classes and existing reachable-body budgets. Preserve final restrictions, exact leaf-only legacy/native/mixed/Activity/interface paths, unsupported platform methods, no abstract/deeper class/ordinary super/reference-argument extension. No publisher, authentication/integrity/licensing/DRM/access-policy work, no final Wine or owner hardware claim. Both packaged native gates and previous D8/NDK/PCM regressions required.

### EI.81 bounded typed inherited ordinary virtual references

Self-authored D8 ordinary Java apps only: existing exact one-layer base/final leaf virtual target witnesses support the existing managed-only typed scalar ABI, including nullable exact admitted base/concrete ordinary identities and modeled String. Source candidate reference shape is not live class admission: actual selected methods require exact admitted class IDs and exact descriptors, existing Ready instance checks and complete target map; no new class allocation from signature, string conversion, array/wide/platform/interface/deep hierarchy or ordinary-super support. Real original/reordered update executes base and symbolic leaf overrides/inherited methods, typed aliases, nullable results, null catch and ordered destroy; five cold/five forced unsupported source-type controls and six isolated wrong argument/return runtime refusals retain exact payload/save. Existing constructor/native/mixed/Activity/interface/NDK/PCM/refusal gates remain unchanged. Native hosted checks on both packages required. No publisher app, authentication/integrity/licensing/DRM/access-policy change, final Wine or owner hardware claim.

### EI.82 bounded exact ordinary direct-parent super dispatch

Only self-authored Android apps: ordinary selected final leaf nonconstructor method may invoke the exact public concrete method declared on its one existing immediate app base, not the leaf override. Separate immutable source and VM witness, exact normalized super opcode/count and original this register; actual runtime value must be original immutable frame identity and actual Ready leaf, not a distinct same-class receiver. Existing concrete/nullable typed scalar arguments/results and inherited field cells, no receiver retag, no dispatch fallback. Real D8 fixture includes seven superclass-calling bodies with primitive/reference/String signatures, exact direct final parent method, same exact reference used for virtual dispatch, four original/reordered v2 launches, five cold/five forced and three isolated wrong identity/typed refusal controls. Exact old payload/save remains through failures. Native packaged Linux/Windows and prior D8/NDK/PCM gates mandatory. No deeper/general interface or platform super, constructor/native/mixed or policy expansion, publisher work, final Wine or owner hardware claim.

### EI.83 bounded ordinary inherited scalar reference instance fields

Self-authored Android apps only: existing one-layer ordinary abstract base may declare scalar exact admitted app base/concrete reference cells, default null, preserving actual Ready class/identity, distinct declaring parent/leaf offsets, hidden same-name cells, final write only in exact declaring constructor and ready child publication. Source candidate field type does not activate class; array, static, String/Object/platform/unallocated and native/mixed expansion refused. Real original/reordered update exercises independent base-constructed Ready child identities, shared mutable aliases, links between ready siblings, null field catch, 6 cold/6 forced and 5 isolated runtime negative controls with exact payload/save. Existing limits, primitive constructor arguments and original refusal on unready publication and unfinished leaf fields preserved. Mandatory both native packaged hosts plus all previous D8/NDK/PCM checks. No publisher app, authentication/integrity/licensing/DRM/access-policy change or final Wine/owner hardware claim.

### EI.84 bounded exact inherited ordinary reference-array fields

Self-authored Android apps only: existing ordinary one-layer base may declare an exact one-dimensional reference array field with a final admitted ordinary component, maintaining existing authoritative parent/leaf cells and array identity, Ready exact elements and null, declaring final writes and independently hidden arrays. This is not array covariance, an abstract component array, primitive or multidimensional array fields, broader static/platform/reference-array call ABI, new heap, constructor/native/mixed or policy work. Actual D8 fixture: original/reordered update, independent arrays, shared aliases and typed elements, null/bounds catch, eight cold/eight forced plus five isolated component/receiver/unready/ArrayStore controls, exact save/payload retained. Earlier genuine base `Node[]` refusal now a still-refused abstract-component base array; previous other gates unchanged. Mandatory Linux/Windows native packaged gate and all prior D8/NDK/PCM checks. No publisher, authentication/integrity/licensing/DRM/access-policy changes or final Wine/owner hardware claim.

### EI.85 exact ordinary final-component array call arguments and returns

Self-authored Android apps only: one-dimensional array identity of an exact final admitted ordinary component is a bounded reference word only in ordinary managed-only nonconstructor methods, including direct/inherited/override and exact direct-parent super dispatch. Source descriptor is not class activation; exact selected class identity and component accessibility, original array handle (or null), exact shape and authoritative Ready element semantics are checked before callee effects and on return. No covariance/base-typed arrays, primitive/multidimensional/platform/unsupported components, widened constructors, Activity helpers, interface, native/mixed signatures, platform clone or policy work. Actual D8 four-part original/reordered update, across real direct and inherited/override/super calls, existing aliases and element mutation, null/bounds, nine cold/nine forced and three isolated runtime controls and exact retained save/payload. Former EI.81 final-component array negative replaced by genuine abstract-component unsupported negative. Mandatory Linux/Windows native packaged gates and all previous D8/NDK/PCM regression gates; no publisher, authentication/integrity/licensing/DRM/access-policy changes or final Wine/hardware claim.

### EI.86 bounded ordinary direct-base class initialization and primitive statics

Self-authored Android apps only: existing ordinary managed-only exact one-layer abstract direct Object base can declare exact primitive nonvolatile static fields and its bounded own static ()V initializer. Exact declaration and symbolic final-leaf alias resolution preserve hidden slots and opposite-staticness shadows; actual admitted owners required, no new class from alias. Only declaring class initializes on static access, and exact base before leaf allocation/own-static use. A leaf initializer may only read its already Ready direct base via exact own/parent symbol (no foreign/sibling/descendant or parent write), existing final-write guard, per-launch once-only state and latched failure without child execution. No abstract-base static reference/array or static-helper, base allocation/constructor invocation in initializer, wider native/mixed, platform/other hierarchy, or policy work. Actual four-part D8 original/reordered update, 4 launches, ten cold/ten forced and one isolated arithmetic-init refusal, exact payload/save; focused failure-latch test. Both native packaged gates plus prior D8/NDK/PCM required. No publisher/authentication/integrity/licensing/DRM/access-policy changes or final Wine/hardware claim.

### EI.87 ordinary inherited primitive static method composition

Self-authored Android apps only: admitted one-layer ordinary abstract direct Object bases may declare exact public bounded concrete static int/void helpers (up to five int words), with legal exact final-leaf symbolic aliases and same-signature static hiding. Source validates declaration/hiding/finalness, no symbolic activation; immutable separate exact helper witness requires both admitted owners and exact opcode, access, descriptor, argument count and existing typed values. Identical declaring-owner initialization behavior, not dynamic receiver or symbolic leaf initialization. Keep constructor, initializer static invoke, ordinary platform/ref/array/wide/nonpublic/native/mixed and deeper class restrictions. Mandatory actual D8 original/reordered update and transactional refusals on both native packages and prior D8/NDK/PCM gates. No publisher, authentication/integrity/licensing/DRM/access-policy changes or final Wine/hardware claim.

### EI.88 exact ordinary read-only initializer helper composition

Self-authored Android apps only: admitted one-layer ordinary base/final leaf may compose exact own-class primitive static initialization through bounded public static int helpers, including nested calls. Independently verified exact linked closure; same active declaring class already Initializing (no reentry or activation), own prepared/default statics and direct parent already Ready, no helper writes, foreign or inherited alias call, object/array/host/native/mixed invocation, handlers, or recursive cycle. Original per-launch once-only and parent/leaf failure latch retained. Real four-part D8 original/reordered update, four actual launches, eleven cold/eleven forced plus one isolated arithmetic failure, exact payload/save. Mandatory both native package gates plus prior independent D8/NDK/PCM regressions. No publisher, authentication, integrity, licensing, DRM or access-policy work or final Wine/hardware claim.
