# GLES 3.1 compute/resource bridge

The new Rust dispatch owns the AArch64 argument and guest-memory contract for
the ten core procedures: direct/indirect compute, image binding, both memory
barriers, and program-interface/resource index/location/name/properties queries.
Native EGL/GLES remains the execution and resource-validation authority. A
current driver below ES 3.1 (or missing the actual native entry point) does not
resolve the new guest procedure through eglGetProcAddress; direct registered
calls return a consumable GL_INVALID_OPERATION. The guest-visible registry
still contains the ten callable names so pre-context loaders remain supported.

On Linux, build the focused target using the same setup as
[LINUX-PORT.md](LINUX-PORT.md). It does not require a visible SDL window:

```sh
cmake --build <linux-build-dir> --target ArmrNativeGlesComputeSmoke
SDL_VIDEODRIVER=offscreen ISOMR_ALLOW_SOFTWARE_GLES=1 LIBGL_ALWAYS_SOFTWARE=1 \
  <linux-build-dir>/ArmrNativeGlesComputeSmoke
# Mesa-only negative control: actually negotiate an ES 2.0 profile.
SDL_VIDEODRIVER=offscreen ISOMR_ALLOW_SOFTWARE_GLES=1 LIBGL_ALWAYS_SOFTWARE=1 \
  MESA_GLES_VERSION_OVERRIDE=2.0 <linux-build-dir>/ArmrNativeGlesComputeSmoke
```

The executable prints its actual driver profile and either
ARMR_GLES_COMPUTE=driver-verified or
ARMR_GLES_COMPUTE=unsupported-profile-refusal-verified; the latter is not a
compute pass. It exercises the real ARMR import bridge and owned shader on the
actual driver. The ES 3.2 Mesa llvmpipe run verified direct SSBO words
(7,10,13,16), indirect words (21,24,0,0) at offset 8, one RGBA8 image
pixel (64,128,191,255), resource reflection parity and truncated results with
untouched canaries, invalid guest memory refusal/indirect range checks, and
shader/program cleanup. Forced actual Mesa ES 2.0 returned null for all ten
procedure lookups and explicit refusals without overwriting guest output.

This is a targeted software-driver result, not completed GLES 3.1
conformance, commercial-game compatibility, Windows/ANGLE support, hardware
GPU validation or FPS improvement.
