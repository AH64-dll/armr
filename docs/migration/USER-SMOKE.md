# Native acceptance checklist for the owner (Linux / Windows)

## Read this first

This is the staged Rust migration, not a finished general Android runtime.
The existing C++ Windows launcher remains unchanged; keep your working
setup and data. Use a fresh checkout, build folder and private test stage,
only the original owned synthetic fixtures. Do not put your normal game
data, accounts, passwords, APK collections, Play services or SDK secrets
into the experimental worker. The sandbox gate is still open. A local
signed or lawfully owned game is not proof its native code is safe.

1. Clone the project, select the latest *reviewed* checkpoint from the
   [living progress ledger](PROGRESS.md), record `git rev-parse HEAD`.
2. Run `python3 xtask/host_preflight.py` (Windows: `python`). It checks
   presence only, not device support or isolation. Record OS/arch, tool
   versions, native dependency pins and binary/fixture hashes. Linux
   Wayland-only without XWayland does not support the current optional
   host shell.
3. Use the [START-HERE](START-HERE.md) commands for portable Cargo and
   inspection/staging. Use new private paths under a trusted filesystem,
   and never edit your original working profiles. If the hash or toolchain
   does not match, stop; do not change the known fixture allowlist.

## Sound check (plan milestone M1, Windows)

1. Install Rust with [rustup](https://rustup.rs), then build as usual with
   `.\windows\Build-ArmrAarch64.ps1`. The summary prints `AudioHostOutput`;
   `armr_audio_host.dll` must be in `native-runtime\win\build\aarch64\`.
2. Tone test, no game needed:
   `cargo run --release -p armr-audio-host --example tone`. You should hear
   two seconds of tone (lower in the left ear, higher in the right) and see
   "played about 88,200 frames in about 2.0 s".
3. Start PvZ. The log should contain `ISOMR_OPENSL_SINK output=host`. Listen
   for music and effects; pause and resume; play a level for a few minutes.
4. Copy the `ISOMR_PRESENT_COST` lines from about a minute of play. Repeat
   once with `$env:ISOMR_GDI_PRESENT = "0"` and note whether the game is
   still visible in the window.
5. If anything sounds wrong, `$env:ARMR_AUDIO = "0"` restores the old silent
   behavior; please report what you heard.

## A. Native Windows (real Windows, VS 2022 x64 Developer PowerShell)

Install the ordinary compiler/toolchain dependencies or explicitly opt
into the public pinned provisioning script. PowerShell 7.3+, native MSVC
x64, Python and Git are required.

    ./xtask/windows_rust_native.ps1 -Provision

This runs the bounded native JIT/portable Rust synthetic suite and actual
CLI package/metadata/guest ELF controls. If supplying trusted clean
pinned Dynarmic and matching Boost paths instead, follow the script's
explicit parameters. To also exercise the exact original staged CPU
Activity, build the fixture from the documented original source recipe
and pass its known digest-matched ELF with `-OwnedCpuElf`. The script
checks the actual bytes before execution. If the host cannot create
symlinks without extra privileges, affected symlink tests are reported
NOT RUN; do not change system privileges for an unrequested test.
The GitHub Actions standard public `windows-2022` runner can run the
synthetic native gate, not your GPU/audio/input acceptance.

For the optional native window, follow [desktop shell](../../native/angle-ffi/desktop/README.md):
matching pinned ANGLE includes/import libraries and runtime DLLs,
Dynarmic import directory and host shell `build-windows.ps1`. Run only
against the original EGL variant's privately staged exact package.
Keep the old C++ launcher and installation unchanged.

## B. Native Linux (real X11/XWayland session)

Provision the pinned native Dynarmic checkout and native development
headers/compilers using [bridge instructions](../../native/dynarmic-ffi/README.md).
Use your distro's trusted packages or exact locally reviewed toolchain for
Rust 1.85.1, CMake/Ninja, C++20, Boost, Python, Clang/LLD and
X11/EGL/GLES development files. No automatic install is required by the
runtime. Build and stage only the original fixture with the matching
[AOSP header/source recipe](../../crates/armr-android/fixtures/activity-abi/README.md).

For one reproducible exact owned-source acceptance matrix, follow
[the native Linux verifier](coverage/owned-linux-matrix.md); it explicitly
requires supplied pinned local tools, writes a fresh private evidence folder,
never downloads, and does not run arbitrary APKs.

First test the owned CPU headless and software EGL routes per
[fixture instructions](../../native/angle-ffi/activity/README.md).
Prepare a local bounded offline canary folder using the optional
`xtask/build_owned_linux.py` recipe only when the exact source-built ELF
digest matches. A headless software pass is not desktop acceptance.

For actual visible window use the same original EGL variant and
[desktop instructions](../../native/angle-ffi/desktop/README.md):
set `ARMR_JIT_LIB` to the matching trusted compiled library directory,
compile the native desktop shell in a fresh folder, and run in a real
graphical session with a 30-second bounded initial smoke:

    /path/to/armr-window/cargo/release/desktop /path/to/private-owned-egl-stage --timeout-seconds 30

Close normally before expiry; timeout is cancellation. If the display or
GPU path is unavailable, report unavailable rather than label a software
pbuffer as a visible result.

## C. Manual evidence (both OSes)

Use the owned canary window only; do not capture other apps or personal
desktop data. Check blue center/yellow top-left/purple bottom-right,
click-release changes center to orange, repeat changes to blue, resize
correctly, focus loss/return (unseen queued press cannot replay), minimize/
restore, key events only in focused owned window, pause/Stop/title-bar
close, restart twice. For an extended actual interactive session on
working hardware, use a longer explicit bounded duration (up to 3600 s)
and close normally; record 30-minute behavior, error/stall logs and
whether guest cleanup or forced cancellation occurred. Do not equate
successful host event delivery with game behavior.

Record actual observed frame/readback, device/driver, OS/backend,
resolution/refresh, power configuration and exact build/fixture SHA.
Use the documented independent [pixel oracle](../../fixtures/migration/native-activity/README.md)
and keep raw local logs. Actual physical timing requires matched scenarios,
multiple runs and control of CPU/GPU load; do not use the noisy shared
cloud subprocess medians as device FPS. Audio remains the explicitly
silent Stage A adapter: no sound-producing claim. Broad audio/device
and general app/ART/GMS integration remain separate.

## D. General admission boundary

Follow [ADR-004](ADR-004-GENERAL-GUEST-ADMISSION.md). The cloud's actual
Bubblewrap namespace smoke refused before execution; do not relax
isolation to run a package. Before wider app admission, native Linux and
Windows need approved real OS-backed isolation and isolated positive/
negative control of file/network/device permissions, worker cleanup and
resource limits. No unsupported identity/attestation/service substitution.
Keep arbitrary game/APK launch disabled until reviewed gates pass.

For a narrow benign **native Linux** isolation candidate check, run
`python3 xtask/linux_isolation_smoke.py` to compile only; on an authorized
host with supported Bubblewrap isolation, explicitly choose
`python3 xtask/linux_isolation_smoke.py --run-native-host`. Only a first-party
static diagnostic checks an owned readonly grant, absent synthetic ambient
sentinel, private tmp write, descriptors 3–255 and a local synthetic host
loopback listener. It must refuse/unverify on setup failure; no weaker fallback.
It does not certify ARMR guest isolation, all descriptors/network or resource
and process-tree limits. This cloud has not run it (namespace setup refused).

Send only the owned test result, relevant error message and exact
checkpoint; do not send private profiles, credentials or real APK data.
