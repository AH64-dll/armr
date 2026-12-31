# ARMR: Rust migration and limits plan

**Revision:** 3.0 (2026-12-26). Revisions 1.1 and 2.0 stay readable in git
history.
**Order of work:** Rust first, tested on Linux. Windows is kept working by
its CI gate and by reading the code; playing on Windows comes later.
**This local continuation (2026-12-28):** the owner switched the working copies to local integration, hands-on app use and recoverable private source checkpoints. No new pull request, push, remote merge or CI dispatch is part of this workflow. The historical milestone text below describes the original PR gates; they are not new publication instructions. Use [the local receipt](LOCAL-2026-12-28.md) for the exact current evidence. Native Windows execution, commercial games and certified Google-dependent behavior are still unverified on this source.

## Current private local status (DR, 30 December)

The table below is the **original v3 baseline**, not the current release state. Use the [current handoff](CURRENT-LOCAL-COMPATIBILITY.md) to distinguish implemented features, evidence on Linux, and outstanding Windows, game and service checks. The local-only instruction above replaces the historic CI workflow for this continuation.

## 0. Baseline when v3 was written

| Part | State |
| --- | --- |
| Rust in the running game host | Done and default, the C++ deleted: libm, number parsing, memory and string functions, `printf`/`scanf`, stdio streams, locales, random numbers, properties, the Android log, `mmap` and its relatives, C++ static destructors, zlib inflate, sound output, files, assets, process state, time, signals, TLS, thread state, guest memory, ELF loading, libdl, guest workers, synchronization, import registration and CPU session policy. |
| `armr` command | Done in Rust: `list`, `import`, `run`, `stop`, `remove`. It replaced the Linux scripts. On Windows it is built and unit-tested by CI; the PowerShell scripts and `Armr.cmd` stay until it has been used there. |
| Linux | The runtime builds, its eight test programs pass, and an own ARM64 test game (`tests/game/`) is imported, run and stopped in CI and on a desktop with an AMD GPU. **No commercial game has run on Linux yet;** that needs the owner's files. |
| Windows | Full build and zero-payload gate in CI. No game run since the Rust modules went in. |
| Still C++ | Dynarmic and profile adapters, native worker and sampling callbacks, JNI, OpenGL ES, OpenSL, scripts, and the Windows shell. Section 4, M5 has the order. |

What changed in revision 3.0, and why:

1. **An own test game replaces "a real game run" as the check for each
   step.** Game files can't be in the repository, so revision 2.0 left every
   step waiting for the owner. `tests/game/` is a small arm64 game, built with
   the NDK, that uses files, threads, C++ exceptions, OpenGL ES, touch and
   sound, and reports what failed. It found more than ten faults on its first
   runs, among them `fprintf` to files, float uniforms and `dlsym`.
2. **No switchable fallback for each Rust module.** Two versions of one libc
   function would both need tests. The proof is the C++ version's own tests,
   comparison with the host C library, and the test game; then the C++ file
   goes, and git history is the way back.
3. **The Rust modules are one static library**, not a DLL each. They need
   guest memory and registers, not isolation. Only sound stays a separate
   library, because the game must run without it.

## 1. Review of revision 1.1

Revision 1.1 was careful about legality, safety and evidence, and the Rust
crates it produced are solid, well-tested building blocks. As a plan to reach
the owner's goals it had six problems.

1. **No path from the work to a running game.** It described a parallel
   rewrite (stages A0 to A6, then B1 to B7) and fourteen checkpoints were
   spent on it. The Rust runtime that resulted admits only self-written
   fixture ELFs whose SHA-256 is on an allowlist; by design it refuses every
   real APK. Nothing in the plan said when or how PvZ, Candy Crush or Cut the
   Rope would run from Rust.
2. **The owner's three problems were scheduled last.** Sound, speed and Play
   services were Stage B, which could start only after full parity of about
   100,000 lines of C++. Sound and the largest speed costs can be fixed in
   the working runtime now, and this revision does that.
3. **Linux had no plan for the code that runs games.** "Linux backend
   explicitly unavailable until implemented" was the whole Linux story for
   the runtime. Measured, the runtime is far more portable than assumed: 22
   of 65 files already compile on Linux and the Win32 use is concentrated in
   a handful of files ([LINUX-PORT.md](LINUX-PORT.md)).
4. **Process instead of engineering.** Most of the document governed six
   agent "lanes", ledger fields and hash bookkeeping. It had no ordering by
   value, no sizes and no definition of done the owner could check by
   playing a game.
5. **It misread how Play services reach ARMR.** ARMR runs no Java or DEX
   code; a game's Java side, including the Play services client library, is
   never executed. GMS only shows up as JNI calls from native code, which the
   `.compat` policy answers. The practical first step is therefore a truthful
   "not installed" answer, and real Play features need a Java runtime first
   (milestone M7).
6. **It allowed pushing to `main` directly.** This revision uses pull
   requests so the owner reviews before anything reaches `main`.

What it got right and this revision keeps: never ship game files or Google
components, never fake Play Integrity or purchases, keep Dynarmic and ANGLE
as pinned native dependencies, keep the C++ runtime working until a
replacement is proven, label what was tested where, and keep the Rust
crates' safety style (checked guest memory, no panics across FFI).

## 2. Goals and limits

* Run the supported games on **Windows 10/11 x64 and Linux x86-64** with
  **sound**, faster than today, from one codebase.
* Move first-party code to **Rust step by step, inside the working
  runtime**, where Rust gives safety or portability. Third-party code
  (Dynarmic, ANGLE, LuaJIT, libvorbis) stays as pinned native dependencies.
* Every milestone ends with something the owner can run. A milestone is
  done when its acceptance check passes on the named platform, not when code
  exists.
* Not goals: emulating a whole Android OS, running arbitrary APKs, bypassing
  anti-cheat, DRM, licensing or Play Integrity.

## 3. Strategy: replace the runtime from the inside

The C++ runtime is the product until a Rust part replaces a C++ part inside
it. Each replacement goes through a small C ABI seam (as `armr_audio_host`
does), passes the tests of the C++ code it replaces and the test game, and
then the C++ file is deleted. [ARCHITECTURE.md](../ARCHITECTURE.md) and
`crates/armr-runtime/src/abi.rs` describe the seam.

The Rust crates from checkpoints C1 to C14 are reused this way:

| Existing crate | Becomes |
| --- | --- |
| `armr-package` (APK/ZIP inspection, staging) | Inspection commands. The importer is the smaller `armr-games` (M4): it replaces files only after a complete import |
| `armr-elf`, `armr-memory` (checked loader and memory) | Candidate replacement for `elf64_loader`/`elf64_modules`, checked by differential tests against the C++ loader on real game libraries (M5) |
| `armr-bionic` (format, numbers, math, time, files, futex) | Leaf functions move into the runtime one family at a time, starting with pure ones (`printf` family, `strtod`, math) (M5) |
| `armr-jni` | Descriptors, string conversion and variadic argument addressing used by the live JNI adapter. The portable VM and array models still have separate tests. |
| `armr-android`, `armr-native-activity` | Reference models and tests for guest activity lifecycle |
| `armr-gfx`, `armr-input`, `armr-audio` | Contracts and tests; `armr-audio-host` (new) is the real audio output |
| `armr-cli` | The `armr` command (M4, done) |
| `armr-launcher`, `armr-session` | A launcher window, later (M4) |

The fixture SHA allowlists stay for the fixture tests. A module that enters
the real runtime gets real-game acceptance checks instead.

## 4. Milestones

Sizes: S is a few focused days of work, M one to two weeks, L several weeks.
They are relative sizes for planning, not promises.

### M0. Sound, pacing, Play services answers, CI: merged, owner test pending

* `crates/armr-audio-host`: PCM decoding (8/16/24/32-bit integer, float,
  either byte order), per-player rings, linear resampling to the device
  rate, channel mapping, mixing, device-clock pacing and device-loss
  fallback; C ABI in `include/armr_audio_host.h`; `tone` example.
* `native_opensles.cpp`: copies each enqueued buffer, hands it to the
  library, and fires the buffer callback once the device has room, so the
  game is paced by the sound card. Play/Pause/Stop/Clear map to the
  library. Without the library or a device it keeps the old timed discard.
  `ARMR_AUDIO=0` forces silence; `ARMR_AUDIO_HOST_LIBRARY` picks another
  library file.
* `Build-ArmrAarch64.ps1` builds the library with Cargo and copies
  `armr_audio_host.dll` next to the runtime.
* `games/lib/frame.lua`: frame slots instead of a fixed sleep
  (`ARMR_FRAME_PACING_FIXED=1` restores the old behavior).
* `games/lib/play-services-absent.compat`, loaded after the per-game file.
* `ISOMR_PRESENT_COST` log line every 120 presents.
* `guest_address_space.cpp`: missing `<cstring>` include (a Linux build fix).
* `.github/workflows/armr-pr-checks.yml`: Rust workspace and audio library on
  Linux and Windows runners, plus the full Windows runtime build and its
  zero-payload test gate, on every pull request.

Verified here: 20 new unit tests (formats, mixer, resampling, blocking
writes, device loss, C ABI) on Linux; Clippy clean for Linux and the Windows
MSVC target; real cpal/ALSA output captured to a WAV file and checked (440 Hz
and 660 Hz at the expected level); the C++ changes compile on Linux with GCC
and Clang (`host_audio.cpp`, `native_opensles.cpp`); the new frame pacing
checked with a scripted clock. The full MSVC build runs in CI on the pull
request.

### M1. Owner check on Windows (S, owner)

Acceptance, on the owner's PC:

1. Install Rust (`rustup`), build with `Build-ArmrAarch64.ps1`, confirm
   `armr_audio_host.dll` is in `native-runtime\win\build\aarch64\`.
2. `cargo run --release -p armr-audio-host --example tone` plays two seconds
   of tone and reports about 2.0 s.
3. Start PvZ. The log shows `ISOMR_OPENSL_SINK output=host`; music and
   effects are audible; pause/resume keeps working; no new stalls.
4. Report the `ISOMR_PRESENT_COST` lines from a minute of PvZ, once with the
   defaults and once with `ISOMR_GDI_PRESENT=0` (and whether the window still
   shows the game).

If sound misbehaves, `ARMR_AUDIO=0` returns to the previous behavior.

### M2. Linux runtime (L)

Port the C++ runtime in the order in [LINUX-PORT.md](LINUX-PORT.md): P1
portable helpers, P2 files, P3 threads/time/process, P4 system EGL/GLES with
direct `eglSwapBuffers` present, P5 SDL2 window and input, P6 executables,
CMake and launch scripts, P7 smoke tests in Linux CI.

Rules: Windows behavior unchanged (the Windows CI job is the guard); one
subsystem per pull request; no Win32 stubs on Linux.

Acceptance: the zero-payload smoke tests pass on Linux CI; on the owner's
Linux PC, PvZ reaches its menu with sound and input.

Progress: P1 to P7 are done apart from the parts below. Left: the owner's
PvZ run on Linux and the fixes it shows, the Unity render-thread present, the
game-window shell and the Candy host. Status and test list are kept in
[LINUX-PORT.md](LINUX-PORT.md).

### M3. Speed (M, measured first)

Order by expected gain, each step measured with the same scene before and
after (`ISOMR_PRESENT_COST`, `ISOMR_CTR_FRAMES`, first-frame time):

1. **Present path.** Every frame currently does a synchronous full-frame
   `glReadPixels` and a GDI blit because ANGLE's D3D11 swap did not show on
   the hosted window. Fix direct presentation (DXGI flip-model swap chain,
   correct child-window or DirectComposition surface), keep GDI as a
   fallback only when direct present is not visible. If a readback is still
   needed, use two pixel-pack buffers so the read never stalls the GPU.
   Linux presents directly from the start.
2. **Guest memory.** The README used to say every guest memory access goes
   through a checked callback, while `dynarmic_adapter.cpp` already
   tries a page table and the Candy Crush probe has an opt-in
   `direct-heap-page-table` option. Measure which path the games take;
   enable Dynarmic's page table (and fastmem where the address space allows)
   for heap and stack ranges, keeping the checked path for unmapped and
   special ranges.
3. **Instrumentation in hot paths.** Per-call `fprintf`, journals and
   breakpoint dispatch should cost nothing when logging is off.
4. **First load (5 to 6 minutes in PvZ).** Profile loader I/O, inflate and
   JIT warm-up; cache safe derived data keyed by file hash.
5. **Thread waits.** M5 step 6 replaces periodic wakeups with condition
   variables and explicit process-exit notifications.

Acceptance: PvZ menu to level at a steady 30 fps or better on the owner's
PC, first load under one minute, no change in game behavior.

### M4. Rust `armr` command on both OSes: Linux done, Windows not used yet

`armr list | import | run | stop | remove`, in `crates/armr-games` and
`crates/armr-cli`. Both build scripts put `armr` next to the game host. An
import that fails leaves the old game in place, saves are kept unless
`remove --saves` asks, and archive entries can't leave the game folder.

Left: use it for a game on Windows, then point `Armr.cmd` at it and delete
`Import-ArmrGame.ps1` and `Start-ArmrGame.ps1`; a launcher window in Rust.

Acceptance: import, run, stop and remove for all three games on both
systems with the same commands.

### M5. Rust takes over the runtime (L, in progress)

One family per pull request, in this order, each built on what Rust owns
already. A step is done when the C++ file is gone and the Linux suite, the
test game and the Windows gate pass.

| Step | C++ files | Lines | Notes |
| --- | --- | ---: | --- |
| 1. libc leaves, stdio, log, mappings, destructors | done | 6,800 | `crates/armr-runtime` |
| 2. Files and assets | Ready for review in #5 | 5,900 | Rust owns descriptors, mounts and assets. Linux maps read-only package data on demand. |
| 3. Time, process, signals, TLS and thread state | Ready for review in #6 | 4,800 | 411 of 999 imports in Rust. Native timer and test callbacks remain. |
| 4. Guest memory | Ready for review in #7 | 4,000 | 418 of 999 imports in Rust. See PROGRESS.md for timings. |
| 5. ELF loader and `dlopen` | Ready for review in #8 | 3,000 | Uses `armr-elf` in the running host. Rust handles 424 of 999 imports. |
| 6. Threads and synchronization | Ready for review in #9 | 4,200 | Rust handles 473 of 999 imports, owns worker lifetimes and runs thread-local destructors at exit. |
| 7. Import registry and CPU sessions | Ready for review in #10 | 8,200 | Rust owns registration, call frames, execution budgets, session caching and profile lifetime. The native Dynarmic and host adapters still need shrinking. See PROGRESS.md. |
| 8. JNI | In progress on `rust-guest-jni` | 18,000 | Rust handles class fields, string conversion and copy ownership, slot and reference layout, primitive and object arrays, local frames, exceptions, handle tables, object contents, member IDs, native registration, MotionEvent, InputDevice, MotionRange, in-memory SharedPreferences, selected framework methods and .compat rules. The desktop JVM adapter is in Rust. Move remaining dispatch out of `guest_jni.cpp`. |
| 9. OpenGL ES and OpenSL | `native_gles`, `native_opensles` | 15,000 | A table of entry points checked against the headers; M6 goes here |
| 10. Scripts, host programs, window | `game_script`, `*_probe`, `ui/`, `launcher/` | 8,700 | `armr` becomes the game host |

Windows and mutable file mappings still populate pages eagerly.

### M6. Audio breadth (M)

OpenSL volume and mute interfaces, URI and Android-file data sources
(decoding through libvorbis and a maintained MP3/AAC decoder), AAudio
(`libaaudio.so`) for newer native games, device changes and default-device
switching, latency tuning (`ring_frames_hint` from the game's buffer size).

### M7. Google Play services (see section 7)

Tier 1 is done in M0. Tier 2, per-game offline answers, goes into each
game's `.compat` file as games are added. Tier 3 needs a Java/DEX runtime
first, which is a separate project decision.

### M8. Packaging (S)

Windows zip with the runtime, `armr_audio_host.dll`, ANGLE, LuaJIT and
Vorbis DLLs; Linux tarball or AppImage. Checksums and a compatibility table
per release. Releases are published only on the owner's word.

## 5. Architecture after migration

The game runtime keeps today's shape (ELF loader, Dynarmic JIT, bionic, JNI,
GLES, OpenSL) and gains a portable host layer:

```text
armr (Rust CLI / launcher) ── import, list, run, stop
   └─ runtime process (C++ today, Rust module by module)
        ├─ platform/host.h        Windows | Linux
        ├─ bionic, JNI, loader    ──► Rust crates over time (M5)
        ├─ GLES/EGL               ANGLE + D3D11 on Windows, system EGL on Linux
        ├─ window + input         Win32 on Windows, SDL2 on Linux
        └─ OpenSL ES ──► armr_audio_host (Rust) ──► WASAPI | ALSA/Pulse/PipeWire
```

C ABI rules for every seam: versioned entry point, fixed-width types,
explicit lengths, opaque handles, no exceptions or panics across the
boundary, a fallback when the library is missing.

## 6. Testing and evidence

* Every pull request: Rust format, Clippy and tests on Linux and Windows
  runners; the full Windows runtime build and zero-payload gate; the Linux
  runtime build and its eight test programs.
* The test game runs on every pull request with a virtual display:
  `tests/game/build.sh`, then `tests/game/run.sh`.
* Things CI cannot show (audible sound, a visible window, frame rate, a real
  game) are checked by the owner with the steps in each milestone and
  [USER-SMOKE.md](USER-SMOKE.md). Results name the game version, OS and
  machine.
* Game files, saves and logs from real games stay on the owner's machine.

## 7. Google Play services

What ARMR can and cannot do:

* **Can:** answer the official availability checks truthfully ("not
  installed", done in M0), so games that treat Play services as optional run
  offline; answer per-game wrapper methods for sign-in, achievements and ads
  as "not signed in" or "unavailable" in their `.compat` files.
* **Can later, with a Java runtime (a separate decision):** run the open
  source microG implementation (Apache-2.0) for the subset it covers, or a
  game's own Java code. This needs DEX execution, which ARMR does not have
  and the plan does not assume.
* **Cannot:** Google sign-in on behalf of a game, Play Billing, Play
  licensing, or Play Integrity. Google and the game's servers decide those;
  faking them would be deceptive and is out of scope. Games that require them
  will not run.

## 8. Risks

| Risk | Mitigation |
| --- | --- |
| Real audio exposes timing bugs the silent path hid | Fallback stays (`ARMR_AUDIO=0`); device loss returns to timed discard automatically |
| Linux port changes Windows behavior | One subsystem per pull request; Windows CI job must stay green |
| Direct present shows a black window on some GPUs | GDI fallback kept, chosen at startup by a visibility check |
| Exact-version game scripts break with game updates | Unchanged from today; profiles name exact versions |
| Rust module replacement changes guest-visible behavior | The C++ code's own tests, comparison with the host C library, and the test game; the owner's games before a release |

## 9. Workflow

Branch from `main`, keep each pull request to one milestone step, describe
what was tested where, and let the owner merge. No force pushes, no direct
pushes to `main`, no releases without the owner's word. Record each merged
step in [PROGRESS.md](PROGRESS.md).
