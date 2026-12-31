# Building ARMR

ARMR builds natively on Windows with MSVC. There is no WSL or MinGW step
anywhere in the Windows build. The Linux build of the runtime core is
separate and described at the end of this page.

## Requirements

| Tool | Notes |
| --- | --- |
| Windows 10/11, x64 | |
| Visual Studio 2022 or newer | "Desktop development with C++" workload (MSVC, Windows SDK) |
| CMake 3.20+ and Ninja | Both must be on `PATH` (the VS installer can provide them) |
| PowerShell 7 (`pwsh`) | Windows PowerShell 5.1 also works for the build itself |
| Git | Used to verify pinned dependency revisions |
| JDK 17+ | Compiles the Java probe and supplies the JVM for the desktop JNI test |
| [Rust](https://rustup.rs) (rustup) | Builds parts of the runtime, the `armr` command and the sound library `armr_audio_host.dll`. The pinned toolchain (1.85.1) installs itself from `rust-toolchain.toml`. |
| [vcpkg](https://github.com/microsoft/vcpkg) | Supplies ANGLE, LuaJIT, libvorbis, Boost headers and Dear ImGui |

Install the vcpkg packages (x64-windows triplet):

```powershell
vcpkg install angle:x64-windows luajit:x64-windows libvorbis:x64-windows boost-headers:x64-windows boost-icl:x64-windows boost-variant:x64-windows "imgui[dx11-binding,win32-binding]:x64-windows"
```

They must all live in the same vcpkg `installed\x64-windows` root, which you
pass as `-AngleRoot`.

## Pinned sources

Three source dependencies are pinned to exact revisions and checked by the
build. Put them under `native-runtime/win/third_party/` (git-ignored), or pass
their paths with the parameters shown further down.

```powershell
$tp = "native-runtime\win\third_party"

# Dynarmic (AArch64 -> x64 JIT)
git clone https://github.com/azahar-emu/dynarmic "$tp\dynarmic"
git -C "$tp\dynarmic" checkout 9d4582339990d4eae53f1dc7160686920fc2075c
git -C "$tp\dynarmic" submodule update --init --recursive

# libwebp 1.0.3 (exact version some games embed)
git clone https://github.com/webmproject/libwebp "$tp\libwebp-1.0.3"
git -C "$tp\libwebp-1.0.3" checkout 0fe1a89dbf1930fc2554dbe76adad5d962054ead

# RapidJSON 1.1.0
git clone https://github.com/Tencent/rapidjson "$tp\rapidjson-1.1.0"
git -C "$tp\rapidjson-1.1.0" checkout f54b0e47a08782a6131cc3d60f94d038fa6e0a51
```

ARMR needs one small Dynarmic patch
(`native-runtime/win/third_party/patches/dynarmic-a64-hook-hint-instructions.patch`,
which forwards the A64 hint-instruction hook option into the translator). The
build applies it to a clean checkout automatically and refuses a checkout
with any other local changes.

## Build

```powershell
.\windows\Build-ArmrAarch64.ps1 `
  -BoostInclude "<vcpkg>\installed\x64-windows\include" `
  -AngleRoot    "<vcpkg>\installed\x64-windows" `
  -JavaHome     "C:\Program Files\Eclipse Adoptium\jdk-21..."
```

`-DynarmicSource`, `-WebP103Source` and `-RapidJson110Source` default to the
`third_party` folders above. Every parameter can also come from an environment
variable (`ISOMR_DYNARMIC_SOURCE`, `ISOMR_BOOST_INCLUDE`, `ISOMR_ANGLE_ROOT`,
`JAVA_HOME`, `ISOMR_WEBP103_SOURCE`, `ISOMR_RAPIDJSON110_SOURCE`).

Outputs land in `native-runtime/win/build/aarch64/`:

| Executable | Purpose |
| --- | --- |
| `ArmrLauncher.exe` | Game picker GUI (run it through `Armr.cmd`) |
| `ArmrCtrEntryProbe.exe` | Profile-driven game host: `--game <id>` |
| `ArmrCandyEntryProbe.exe` | Dedicated Candy Crush host |
| `Armr*Smoke.exe` | Zero-payload self-tests used by the test gate |

`-Clean` wipes the build directory first. `-CoreOnly` skips the game host and
is what the test gate uses.

## Test gate

`windows\Test-NativeAarch64.ps1` takes the same parameters, rebuilds with
`-CoreOnly` under `/W4 /WX`, and runs every zero-payload smoke test (ELF
loading, the libc layer, threads, JNI, GLES, audio). It needs no game files.
Run it under PowerShell 7.

Rebuild without `-CoreOnly` afterwards to get the game host back.

## Troubleshooting

- **`\<folder> was unexpected at this time`**: a `PATH` entry contains a stray
  `"`. The build script strips quotes from `PATH` for its own process, but
  other tools may still trip on it; fix the entry in your environment.
- **"Dynarmic source has local changes"**: start from a clean checkout at the
  pinned revision; the build applies the ARMR patch itself.
- **Candy probe "provenance is not current"**: the Candy host refuses to run
  a binary built from different sources. Rebuild.

## Linux: runtime core and host tests

The Linux port is in progress (see
[migration/LINUX-PORT.md](migration/LINUX-PORT.md)). Today Linux builds the
runtime, the game host `ArmrCtrEntryProbe`, the sound library and the `armr`
command, with graphics through the system EGL/OpenGL ES driver in an SDL2
window. ARMR's own test game runs; no commercial game has been tried on
Linux yet, and the steps below are how to try one. You need
[Rust](https://rustup.rs).

On Debian or Ubuntu (x86-64):

```bash
xtask/linux_core.sh --provision
```

`--provision` installs the packages with `apt` (`build-essential cmake
ninja-build pkg-config git libluajit-5.1-dev libvorbis-dev rapidjson-dev
libboost-dev default-jdk-headless libsdl2-dev libegl-dev libgles-dev`, plus
Mesa and `xvfb` so the graphics test also runs without a desktop); leave it
out once they are installed.
The script fetches Dynarmic at the pinned revision into `.armr-work/`,
applies the runtime's Dynarmic patch, builds into
`native-runtime/linux/build/` and runs eight host tests with `ctest`.
The `desktop-jni` test loads the JDK's JVM library and exercises the
in-process bridge with `java-stubs/isomr/Probe.java`. The normal game
host uses the compatibility runtime. These tests need no game files. The graphics test opens a hidden window on your
desktop, or on a virtual X server when there is no desktop.

To run the test game, install the Android NDK, set `ANDROID_NDK_HOME`, and run
`tests/game/build.sh` and `tests/game/run.sh`.

To try a game on Linux after the build (PvZ is the profile-driven game; the
Candy Crush host is not on Linux yet):

```bash
cd native-runtime/linux/build
./armr import pvz1 ~/Downloads/<your pvz file>.xapk
./armr run pvz1 --wait
```

`./armr` alone lists the other commands. Without `--wait` the game runs in the
background and writes its log to `.runtime/`; `./armr stop pvz1` ends it.

The game window uses X11 (XWayland on Wayland desktops). Set
`SDL_VIDEODRIVER=wayland` to try native Wayland.

### Using the Linux CI runtime without building it

From a passing **ARMR pull request checks** run, download the
`armr-linux-runtime` artifact. Extract the GitHub ZIP, then unpack its
`armr-linux-runtime.tar.gz` in a new directory. The inner tar preserves the
execute bits of `armr` (the CLI) and `ArmrCtrEntryProbe` (the game host).
The third binary, `libarmr_audio_host.so`, is the Rust audio backend. It is
included even when no usable audio device is present.

Use the matching source checkout for game profiles and scripts. From its
root, where `games/` lives:

```sh
export ARMR_HOME="$PWD"
export ARMR_BUILD_DIR="/absolute/path/to/unpacked/armr-linux-runtime"
(cd "$ARMR_BUILD_DIR" && sha256sum --check SHA256SUMS)
test "$(git rev-parse HEAD)" = "$(cat "$ARMR_BUILD_DIR/BUILD-COMMIT")"
"$ARMR_BUILD_DIR/armr" list
```

This is an **Ubuntu 24.04 x86-64 CI build, not a standalone installer**.
Install the matching Linux runtime dependencies listed above; the archive
contains no system libraries, game payloads, accounts, or saves. CI runs
the project's own test game using the unpacked host. It doesn't establish
commercial game support, physical GPU performance, or audible output.
Debug/test programs and the static library are separate under
`armr-linux-build-diagnostics` for failed or manually requested runs.

### Windows: verify the project's own Android game

On an x64 Windows machine with a native ARMR build, Python 3.10+, and the
Windows Android NDK installed, run from the repository root:

```powershell
python tests/game/build.py
if ($LASTEXITCODE -ne 0) { throw 'Android guest build failed' }
python tests/game/verify_host.py --build-dir native-runtime/win/build/aarch64
```

Set `ANDROID_NDK_HOME` to your NDK directory if needed. The verifier builds
on the existing profile-driven host and consumes only the project’s
`tests/game/build/testgame.apk`. It imports that package into an isolated
temporary game library, checks the guest’s own JNI, graphics, scripted
touch and sound-buffer report, then verifies detached run, stop and remove.
A pass is not an audible-device, commercial-game, or performance result.

### Local import tracing

For a diagnostic launch, set `ARMR_IMPORT_TRACE=1` before starting the native
host. This restores the first 20,000-call window of filtered per-import
`ISOMR_DISPATCH` lines. Ordinary gameplay does not format or print those
lines. The bounded recent-call history remains available on errors, and GL,
JNI and census traces retain their own independent flags.
