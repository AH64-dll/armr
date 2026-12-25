# ARMR: Rust migration and limits plan

**Revision:** 2.0 (2026-12-25). Replaces revision 1.1, which stays readable in
git history (`git show 7cbc53f:docs/migration/RUST-MIGRATION-PLAN.md`).
**Starting point:** `main` at `7cbc53f` (C14R), identical to `rust-migration`.
**Changes land by pull request into `main`; the owner merges.**

## 0. Where things stand

| Goal | Before this revision | After this revision's first pull request |
| --- | --- | --- |
| Sound | Silent. OpenSL buffers were timed and thrown away. | Real output through a Rust library (WASAPI on Windows, ALSA/PulseAudio/PipeWire on Linux). Falls back to the old silent pacing when the library or a device is missing. **Needs a Windows test with a real game.** |
| Speed | PvZ about 8 fps, 5 to 6 min first load. | Frame loop no longer adds a fixed 16 ms after slow frames. A log line (`ISOMR_PRESENT_COST`) now measures the GDI present fallback so the next speed step is chosen from numbers. Bigger wins are milestone M3. |
| Google Play services | Unknown GMS calls fail closed. | Shared, truthful "Play services not installed" answers (`games/lib/play-services-absent.compat`). Sign-in, billing and Play Integrity stay unavailable; section 7 says why. |
| Linux | Rust crates build and test; the game runtime is Windows-only. | Measured port inventory ([LINUX-PORT.md](LINUX-PORT.md)); the sound library and its runtime glue already build on Linux. The runtime port is milestone M2. |
| Rust ownership | 48k lines of Rust that run only self-written test fixtures. | First Rust component inside the real runtime (sound). Section 3 sets the order for the rest. |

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
does), ships behind a fallback, and is verified with a real game before the
C++ path is deleted.

The Rust crates from checkpoints C1 to C14 are reused this way:

| Existing crate | Becomes |
| --- | --- |
| `armr-package` (APK/ZIP inspection, staging) | The importer behind the Rust `armr` CLI on both OSes (M4), replacing `Import-ArmrGame.ps1` |
| `armr-elf`, `armr-memory` (checked loader and memory) | Candidate replacement for `elf64_loader`/`elf64_modules`, checked by differential tests against the C++ loader on real game libraries (M5) |
| `armr-bionic` (format, numbers, math, time, files, futex) | Leaf functions move into the runtime one family at a time, starting with pure ones (`printf` family, `strtod`, math) (M5) |
| `armr-jni`, `armr-android`, `armr-native-activity` | Reference implementations and tests for the C++ JNI model; migration after M5's leaf work |
| `armr-gfx`, `armr-input`, `armr-audio` | Contracts and tests; `armr-audio-host` (new) is the real audio output |
| `armr-cli`, `armr-launcher`, `armr-session` | The cross-platform `armr` command and launcher (M4) |

The fixture SHA allowlists stay for the fixture tests. A module that enters
the real runtime gets real-game acceptance checks instead.

## 4. Milestones

Sizes: S is a few focused days of work, M one to two weeks, L several weeks.
They are relative sizes for planning, not promises.

### M0. Sound, pacing, Play services answers, CI (this pull request): done, owner test pending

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

Progress: P1, P2, the core of P3, P4, a standalone P5 window and the P6
game host and scripts are done in the second pull request (branch
`linux-runtime-port`); five host tests pass on Linux. What remains is the
owner's PvZ run on Linux and the fixes it shows, the Unity render-thread
present, the game-window shell and the Candy host. Status and test list are kept in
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
   through a checked callback, while `aarch64_guest_session.cpp` already
   tries a page table and the Candy Crush probe has an opt-in
   `direct-heap-page-table` option. Measure which path the games take;
   enable Dynarmic's page table (and fastmem where the address space allows)
   for heap and stack ranges, keeping the checked path for unmapped and
   special ranges.
3. **Instrumentation in hot paths.** Per-call `fprintf`, journals and
   breakpoint dispatch should cost nothing when logging is off.
4. **First load (5 to 6 minutes in PvZ).** Profile loader I/O, inflate and
   JIT warm-up; cache safe derived data keyed by file hash.
5. **Thread waits.** `ISOMR_SYNC_POLL_MS` and polling waits in
   `bionic_sync.cpp`: replace polling with real wakeups.

Acceptance: PvZ menu to level at a steady 30 fps or better on the owner's
PC, first load under one minute, no change in game behavior.

### M4. Rust `armr` command and launcher on both OSes (M)

`armr import <game> <package>`, `armr list`, `armr run <game>`, `armr stop`,
built from `armr-cli`, `armr-package` and `armr-launcher`. It replaces the
PowerShell import/start scripts and works the same on Linux. The ImGui
launcher can stay until the Rust launcher has the same features.

Acceptance: import, run, stop and remove for all three games on Windows and
Linux with the same commands.

### M5. Rust takes over runtime modules (L, ongoing)

One family per pull request, each with a differential test against the C++
code it replaces and a game run: (1) pure libc leaf functions from
`armr-bionic`; (2) the ELF loader and relocation from `armr-elf`, checked on
the real game libraries; (3) file and path emulation; (4) threads and
synchronization; (5) the JNI model. Delete the C++ version only after a
release with the Rust one as default.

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
  runners; the full Windows runtime build and zero-payload gate; Linux
  runtime smoke tests once M2 lands.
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
| Rust module replacement changes guest-visible behavior | Differential tests against the C++ code plus a game run before switching |

## 9. Workflow

Branch from `main`, keep each pull request to one milestone step, describe
what was tested where, and let the owner merge. No force pushes, no direct
pushes to `main`, no releases without the owner's word. Record each merged
step in [PROGRESS.md](PROGRESS.md).
