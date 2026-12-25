# Shared Activity + owned worker + GLES media canary

Original diagnostic source only. Requires the opt-in shared-worker NativeActivity driver with the owner-thread media and input adapter, no arbitrary APK/ELF load. The standalone script builds this exact freestanding AArch64 fixture against the pinned original AOSP NativeActivity layout and public Khronos declarations, embeds the resulting image into a host diagnostic at compile time, and supplies only its freshly generated synthetic file marker. No user-account, game, installation or system-profile input.

Actual Linux software-Mesa acceptance, using the shared primary media/input adapter:
- Actual guest pthread admission and JNI attach/class identity.
- Read an exact bound immutable AAsset and a pre-opened read-only virtual file, reject a missing unbound sibling, call AAPCS64 pow; guest joins the worker before media.
- Owner creates a real software EGL context; the instanced GLSL draws differ by the worker result and actual delivered pointer-UP input. Two 16×16 BGRA frames, 512 exact pixel comparisons.
- Saved bytes attest worker result, phase and swap count; pause, remove input/window, destroy and JNI unload retire all scoped resources.
- A separate deliberate worker tries a primary-owned GL import. The guest worker admits and attaches, attempts forbidden media, fails, implicitly detaches and finishes. The real adapter call counter and swap count both stay at zero; active owners and JNI roots both return to zero.

The media route is a same-session, **not simultaneous graphics from guest workers** test. Native backend calls stay on the owning thread; no guest callback can supply a host graphics pointer. Offscreen software Mesa only, no actual physical display/GPU, Android package installation, phone/device, game compatibility or FPS. Existing runtime/setup requirements remain those of the pinned AArch64 and Mesa synthetic fixtures.

## Reproduce

From the repository root run `native/angle-ffi/fixtures/run-shared-activity-linux.sh` with the pinned `ARMR_JIT_LIB`, `ARMR_NATIVE_ACTIVITY_HEADER`, `AARCH64_CLANG`, `AARCH64_LLD` and `EGL_HEADERS` in your environment. Provide EGL/GLES host headers/libraries to the C compiler (`CPPFLAGS`, `EGL_LINK`, `GLES_LINK`). This script uses offline locked Cargo resolution. It takes no user workload path and creates a private temporary first-party ELF and file, then removes them on completion.

Verified AArch64 guest source SHA-256 `cfee86255d04de02a327c06727f7d1ef8b5f414c88106225e09c23be338850dd`. The pinned Clang19/LLD19 build produced ELF SHA-256 `8e1dc72f6707e40b874edf26942169ab55ba27fe1ae7fc2187f8f116ce84fb16`. The complete C14 composition used the reviewed core/platform, recovered JNI stream source and the final bounded shared owner adapter (c3d6b4919268c6880b71642f2a05bed03ea563ae before integration).

Actual successful output: `ARMR_SHARED_OWNED_MEDIA PASS`. This is separate from the previous native OpenSL timed-discard test; same-session OpenSL dispatch and exact combined APK staging/admission are still outstanding. No host audio or hardware claim.
