# Linux port of the ARMR runtime: measured inventory

The game runtime under `native-runtime/win/` is the code that actually runs
games today. Plan revision 2.0 ports it to Linux instead of waiting for a
complete Rust rewrite (see [RUST-MIGRATION-PLAN.md](RUST-MIGRATION-PLAN.md),
milestone M2). This page records how much of it is Windows-specific, measured
on 2026-12-25 against commit `7cbc53f` plus this branch.

## How it was measured

For every `.cpp` file, `g++ -std=c++20 -fsyntax-only -I. -I..` was run on
Ubuntu 24.04 with no third-party headers installed. "Passes" means the file
and everything it includes is already valid, portable C++. "Needs X" means
only a third-party header was missing (Dynarmic, EGL/GLES, JNI, RapidJSON,
libwebp), all of which exist on Linux; the check stops there, so such a
file may still hold Win32 code further down. "Blocked by windows.h" means the file
uses Win32 directly. "Win32 uses" counts lines that name common Win32 types
or calls (HANDLE, DWORD, HWND, CreateFileW, GetEnvironmentVariableW, Sleep,
VirtualAlloc, GetTickCount64, events, wide-string conversion and so on), a
rough size of each file's porting work.

## Summary

* 65 translation units, about 102,600 lines, about 506 lines naming Win32.
* 22 files already pass the Linux compile check unchanged (after this
  branch's one-line `<cstring>` fix in `guest_address_space.cpp`).
* 10 more stopped first at a third-party header that Linux has (they can
  still use Win32 further down; the check stops at the first missing header).
* 33 include `windows.h`. The Win32 use is concentrated: `bionic_files.cpp`
  (file system emulation), `native_gles.cpp` (window surface and the GDI
  present fallback), the game window and overlay in `ui/`, the two probe
  executables, and `bionic_time/threads/process/thread_state.cpp`. Most other
  files use one to eight Win32 calls (environment variables, tick counts,
  sleeps) that a small portable helper header replaces.

## Status after the first port (branch `linux-runtime-port`)

Done and tested on Ubuntu 24.04 (x86-64, GCC 13):

* **P1 host layer**: `native-runtime/win/aarch64/host_platform.h/.cpp`
  (environment, clocks, sleeps, thread ids, names, priority and affinity,
  CPU time, memory status, random bytes, page reserve/commit/protect, paths,
  dynamic libraries, UTF-8 path conversion). One Windows and one POSIX
  implementation; the Windows one makes the same Win32 calls the files made
  before.
* **P2 file system**: `bionic_files.cpp` keeps its Windows code and gains a
  POSIX side in `bionic_files_posix_helpers.inc` and `bionic_files_posix.inc`
  (the LLVM `Unix/*.inc` pattern). Same guest-visible checks and errors as
  Windows, including the containment rules: `..` is refused, files are created
  relative to a parent directory checked to sit under the mount, and every
  opened file is checked again by its final path, so a link that leads out
  of a mount is refused. Byte-range locks use Linux open-file-description
  locks, which have the per-open-file behaviour the Windows code emulates.
* **P3 threads, time, process**: the waitable-timer `nanosleep` backend uses
  `clock_nanosleep`; thread priority and affinity use `setpriority` and
  `sched_setaffinity`; worker CPU sampling uses per-thread CPU clocks. Also
  fixed an operator-precedence bug in the `clock_gettime` syscall handler
  that affected both hosts.
* **Build and tests**: `native-runtime/win/aarch64/linux.cmake` (used by
  `CMakeLists.txt` on Linux) builds `ArmrRuntimeCore` and four host tests;
  `xtask/linux_core.sh [--provision]` fetches Dynarmic at the pin, applies the
  runtime's Dynarmic patch, builds and runs `ctest`. CI runs it on every pull
  request (`native-linux` job).

| Test | What it checks | Linux | Windows |
| --- | --- | --- | --- |
| `ArmrAarch64Smoke` | Dynarmic runs AArch64 code (add, memory, SVC) | pass | existing gate |
| `ArmrBionicFilesSmoke` (new) | 37 checks: open/read/write/pread/pwrite/truncate/stat, read-only mount, mkdir/readdir/rename/unlink/rmdir, `..` and link escapes, locks between two open files, `/dev/urandom`, `/proc/cpuinfo`, pipes, `statvfs` | pass | added to the gate |
| `ArmrBionicWaitableTimerSmoke` | guest `nanosleep` timer, failures and overflow | pass | existing gate |
| `ArmrHostPlatformSmoke` (new) | the host layer itself | pass | added to the gate |
| `ArmrElf64Smoke` | the loader, libc, threads, files, JNI and OpenSL on a synthetic guest | pass | existing gate |
| `tests/game` (new) | an own arm64 game, imported and run by `armr` | pass | not run |
| `ArmrNativeGlesSmoke` | the whole guest GLES layer: strings, state, textures, renderbuffers, framebuffers, shaders, programs, uniforms, draws, pointer input, close, present, shutdown | pass (Mesa, Xvfb) | existing gate |

The two new tests also pass under AddressSanitizer and
UndefinedBehaviorSanitizer on Linux.

* **P4 graphics and P5 window (standalone window)**: `native_gles.cpp`
  keeps its ANGLE/Win32 code and gains a POSIX side
  (`native_gles_posix_helpers.inc`, `native_gles_posix.inc`): the system
  EGL and OpenGL ES (Mesa or the GPU vendor's driver) render into an SDL2
  window, and `eglSwapBuffers` shows the frame, so Linux needs no CPU
  readback. Mouse, keyboard and text input come from SDL and enter the same
  queues as the Win32 messages. `host_window_sdl.cpp` is the only file that
  sees X11 (through SDL), so X11 macros never reach the runtime. X11 is the
  default; Wayland sessions run it through XWayland, and
  `SDL_VIDEODRIVER=wayland` selects native Wayland (not tested yet). EXT entry
  points the system driver does not export are looked up with
  `eglGetProcAddress`.

* **P6 game host and scripts**: `ctr_entry_probe.cpp` (the
  `--game <id>` host) builds on Linux; `main` converts UTF-8 arguments to the
  wide strings the probe already uses, paths use the host separator, and the
  library scan uses `std::filesystem`. The Rust `armr` command imports,
  starts and stops games. `xtask/linux_core.sh` builds it and the sound
  library next to the host.

52 of the 65 original translation units now compile on Linux. The 13 that do
not are the game-window shell and the programs that need Win32:

* `ui/game_window.cpp`, `ui/chat_head_overlay.cpp` (the ARMR shell with
  title bar, toolbar and overlay; the plain SDL window replaces it on Linux
  for now)
* the other probes and tools: `candy_entry_probe.cpp` (the dedicated Candy
  Crush host), `elf64_probe.cpp`, `profile_probe.cpp`, `armr_call_view.cpp`
* smokes that need Win32: `chat_head_smoke.cpp`, `bionic_jumps_smoke.cpp`,
  `candy_entry_smoke.cpp`, `thread_smoke.cpp`, `guest_jni_desktop_smoke.cpp`
  (P6, P7)
* `candy_webp_103_shim.cpp` (needs the pinned libwebp 1.0.3 source; builds
  once the Linux script fetches it)

Next: run PvZ on a real Linux PC (only the owner has the game files), then
fix what it finds. Known gap: Unity games draw on a render thread into
pbuffers that the Windows path composites with GDI; Linux still needs a GL
blit for that path. Then the game-window shell on SDL2 and the Candy host.

## Port order

1. **P1 portable helpers** (`host_platform.h`, done): environment variables, UTF-8
   paths, monotonic time, sleep, thread ids, page allocation and protection
   (`VirtualAlloc`/`mmap`), dynamic libraries. Replace the scattered one-line
   uses first; this unblocks about twenty files.
2. **P2 file system** (`bionic_files.cpp`, done): replace `CreateFileW`/
   `FindFirstFileW`/attributes with `std::filesystem` plus POSIX `open`/`stat`
   where Android semantics need file descriptors. Keep the guest path
   translation and sandbox root logic unchanged.
3. **P3 threads, time, process** (done for what the core uses) (`bionic_threads`, `bionic_time`,
   `bionic_process`, `bionic_thread_state`, `bionic_sync`): Win32 events and
   waitable timers become `std::condition_variable`/`futex` and
   `clock_nanosleep`; thread priority and affinity map to `pthread`.
4. **P4 graphics**: on Linux use the system EGL/GLES (Mesa or the GPU
   vendor's driver) instead of ANGLE. `native_gles.cpp` already speaks
   EGL/GLES; only window-surface creation and the GDI present fallback are
   Win32. Present directly with `eglSwapBuffers`, so Linux never needs the
   CPU readback.
5. **P5 window and input** (`ui/game_window.cpp`): an SDL2 (zlib license)
   window gives X11 and Wayland, mouse, keyboard and touch in one backend;
   keep the Win32 window on Windows. The chat-head overlay is optional and
   can stay Windows-only at first.
6. **P6 executables and build**: `ctr_entry_probe.cpp` and
   `candy_entry_probe.cpp` take wide `argv`; use UTF-8 `main` on Linux. Make
   `CMakeLists.txt` select ANGLE/DLL staging on Windows and system packages
   (`dynarmic` source, `luajit`, `vorbisfile`, `EGL`, `GLESv2`, `SDL2`) on
   Linux. Games are imported and started by the Rust `armr` command
   (milestone M4).
7. **P7 tests**: build and run the zero-payload smoke tests on Linux in CI.

Dynarmic, LuaJIT, libvorbis, RapidJSON and libwebp all build on Linux x86-64,
and Dynarmic's x64 backend is the same one Windows uses.

## File-by-file

As measured on 2026-12-25. Since then the locale, format, log, mapping, math,
memory-operation, number, property, random, stdio and `atexit` files moved to
Rust (`crates/armr-runtime`).

### Core runtime

| File | Lines | Win32 uses | Linux compile check today |
| --- | ---: | ---: | --- |
| `bionic_files.cpp` | 3564 | 122 | blocked by `windows.h` |
| `bionic_time.cpp` | 1616 | 19 | blocked by `windows.h` |
| `bionic_threads.cpp` | 2184 | 17 | blocked by `windows.h` |
| `bionic_process.cpp` | 1683 | 14 | blocked by `windows.h` |
| `bionic_thread_state.cpp` | 547 | 10 | blocked by `windows.h` |
| `aarch64_profile_runtime.cpp` | 2720 | 9 | needs `EGL/egl.h` |
| `elf64_modules.cpp` | 553 | 8 | blocked by `windows.h` |
| `aarch64_guest_session.cpp` | 3647 | 7 | blocked by `windows.h` |
| `game_script.cpp` | 2486 | 7 | blocked by `Windows.h` |
| `elf64_loader.cpp` | 1162 | 6 | blocked by `windows.h` |
| `guest_heap.cpp` | 2583 | 5 | blocked by `windows.h` |
| `import_registry.cpp` | 1015 | 5 | blocked by `Windows.h` |
| `bionic_sync.cpp` | 1563 | 2 | blocked by `windows.h` |
| `desktop_jvm.cpp` | 408 | 2 | needs `jni.h` |
| `guest_jni.cpp` | 16921 | 2 | blocked by `windows.h` |
| `bionic_log.cpp` | 449 | 1 | blocked by `windows.h` |
| `bionic_tls.cpp` | 308 | 1 | blocked by `windows.h` |
| `game_profile.cpp` | 157 | 1 | blocked by `windows.h` |
| `bionic_assets.cpp` | 546 | 0 | passes |
| `bionic_atexit.cpp` | 65 | 0 | passes |
| `bionic_dynamic_loader.cpp` | 822 | 0 | passes |
| `bionic_format.cpp` | 1441 | 0 | passes |
| `bionic_jumps.cpp` | 170 | 0 | passes |
| `bionic_locales.cpp` | 732 | 0 | passes |
| `bionic_mappings.cpp` | 513 | 0 | passes |
| `bionic_math.cpp` | 326 | 0 | passes |
| `bionic_memory.cpp` | 374 | 0 | blocked by `windows.h` |
| `bionic_memory_ops.cpp` | 1070 | 0 | passes |
| `bionic_numbers.cpp` | 381 | 0 | passes |
| `bionic_properties.cpp` | 95 | 0 | passes |
| `bionic_random.cpp` | 89 | 0 | passes |
| `bionic_runtime.cpp` | 450 | 0 | needs `EGL/egl.h` |
| `bionic_signals.cpp` | 361 | 0 | passes |
| `bionic_stdio.cpp` | 840 | 0 | passes |
| `ctr_entry_bridge.cpp` | 370 | 0 | needs `EGL/egl.h` |
| `guest_address_space.cpp` | 498 | 0 | passes |
| `guest_function_table.cpp` | 203 | 0 | passes |

### Graphics and audio

| File | Lines | Win32 uses | Linux compile check today |
| --- | ---: | ---: | --- |
| `native_gles.cpp` | 12173 | 38 | blocked by `windows.h` |
| `host_audio.cpp` | 231 | 8 | passes |
| `native_opensles.cpp` | 1357 | 0 | passes |

### Window and overlay (Win32/GDI)

| File | Lines | Win32 uses | Linux compile check today |
| --- | ---: | ---: | --- |
| `ui/game_window.cpp` | 1331 | 29 | blocked by `windows.h` |
| `ui/chat_head_overlay.cpp` | 900 | 22 | blocked by `windows.h` |

### Executables (main)

| File | Lines | Win32 uses | Linux compile check today |
| --- | ---: | ---: | --- |
| `armr_call_view.cpp` | 625 | 26 | blocked by `windows.h` |
| `ctr_entry_probe.cpp` | 808 | 14 | blocked by `windows.h` |
| `candy_entry_probe.cpp` | 1762 | 3 | blocked by `windows.h` |

### Per-game fast paths

| File | Lines | Win32 uses | Linux compile check today |
| --- | ---: | ---: | --- |
| `candy_entry_bridge.cpp` | 2332 | 13 | blocked by `windows.h` |
| `candy_webp_host.cpp` | 272 | 4 | blocked by `windows.h` |
| `candy_rapidjson_host.cpp` | 443 | 0 | needs `rapidjson/document.h` |
| `candy_vorbis_host.cpp` | 714 | 0 | needs `EGL/egl.h` |
| `candy_webp_103_shim.cpp` | 19 | 0 | needs `src/webp/decode.h` |
| `pvz_inflate_host.cpp` | 273 | 0 | blocked by `windows.h` |

### Tests and probes

| File | Lines | Win32 uses | Linux compile check today |
| --- | ---: | ---: | --- |
| `elf64_smoke.cpp` | 19243 | 52 | blocked by `windows.h` |
| `thread_smoke.cpp` | 384 | 28 | blocked by `windows.h` |
| `candy_entry_smoke.cpp` | 1457 | 10 | blocked by `windows.h` |
| `bionic_waitable_timer_smoke.cpp` | 424 | 9 | passes |
| `bionic_jumps_smoke.cpp` | 227 | 5 | blocked by `windows.h` |
| `chat_head_smoke.cpp` | 218 | 3 | blocked by `windows.h` |
| `guest_jni_desktop_smoke.cpp` | 409 | 2 | needs `EGL/egl.h` |
| `native_gles_smoke.cpp` | 2620 | 2 | needs `EGL/egl.h` |
| `aarch64_smoke.cpp` | 169 | 0 | needs `dynarmic/interface/A64/a64.h` |
| `bionic_jumps_fixture.cpp` | 212 | 0 | passes |
| `candy_entry_fixture.cpp` | 343 | 0 | passes |
| `elf64_fixture.cpp` | 583 | 0 | passes |
| `elf64_probe.cpp` | 91 | 0 | blocked by `windows.h` |
| `profile_probe.cpp` | 79 | 0 | blocked by `windows.h` |
