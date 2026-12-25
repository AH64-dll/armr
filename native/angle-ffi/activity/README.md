# Optional guest NativeActivity EGL adapter (Stage A)

`NativeGles<B>` implements the shared Rust NativeActivity driver's media trait. It dispatches the guest's actual NDK/EGL/GLES imports; the guest owns its callbacks, surface/context lifecycle, play state and all pixels. The host supplies a validated target and chooses a presentation mode. No VM tools, game content, SDK accounts, commercial services or native pointers are exposed to the guest. As with the driver, this is a restricted runtime for **owned fixtures**, not an untrusted-code security boundary.

## Repeat the reference case on Linux

1. Provision the pinned Dynarmic owned native library separately. Set `ARMR_JIT_LIB` to its containing directory.
2. Use the project's `crates/armr-android/fixtures/activity-abi/build.py` to compile the first-party `fixtures/migration/native-activity/activity.c` **EGL** variant. Supply a matching AOSP `native_activity.h` (digest pinned by the recipe), Clang with the AArch64 frontend, LLD, and the public Khronos EGL/GLES2 headers (`--egl-headers`, pointing to the include directory containing `EGL/`, `GLES2/`, and `KHR/`). Example:

       python3 crates/armr-android/fixtures/activity-abi/build.py \
         --source-dir fixtures/migration/native-activity --native-header /path/native_activity.h \
         --clang /path/clang --lld /path/ld.lld --egl-headers /path/to/include \
         --out /tmp/owned-activity-egl.so

3. Package the original binary manifest and ELF as a local unsigned test package; use the program's own staging path in a private directory. No installation or APK authentication occurs:

       python3 fixtures/migration/native-activity/build_unsigned_fixture.py --trusted-owned-elf /tmp/owned-activity-egl.so --out /tmp/owned-egl.apk
       cargo run --locked -p armr-cli --features import-apk -- stage-apk --authorized-local-apk /tmp/owned-egl.apk /tmp/fresh-owned-stage

4. Install the host EGL/GLES development headers, libraries, and a software EGL implementation that supports surfaceless pbuffers. Then run:

       native/angle-ffi/fixtures/run-activity-linux.sh /tmp/fresh-owned-stage

   `CPPFLAGS`, `EGL_LINK` and `GLES_LINK` override nonstandard native include/library names. `MESA_SHADER_CACHE_DISABLE=true` is useful on file-restricted builders. The temporary executable is fresh and isolated; nothing downloads automatically.

Expected: two actual AArch64 onCreate calls, original scene drawn blue, motion-up changes it to orange, another orange draw following destruction and recreation with the guest's five saved bytes. Each of the three 16×16 images is compared in full (both asymmetrical markers, field, all channels, orientation). Pause/redraw must not present; Stop and destruction must release guest allocations. This evidence is for a software pbuffer and the explicitly allowlisted guest ELF selected from this locally staged APK's manifest, **not** a signed/installed APK, a visible desktop window, ANGLE on Windows, game FPS, physical GPU, or audible sound. If the optional native path is unavailable the command must report failure, not simulated success.
