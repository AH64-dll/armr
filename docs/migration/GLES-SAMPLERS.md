# Driver-backed sampler objects

The existing ten GLES 3.0 sampler APIs now route through Rust; the four
standard GLES 3.2 signed/unsigned parameter APIs are additionally registered.
Native EGL/GLES remains the authority for actual texture-unit bindings,
parameter values, filtering and retention of a deleted object bound elsewhere.
The separate EXT/OES integer-border aliases remain outside this migration.

The earlier sampler bridge read/wrote four words for every parameter (including
single-word pnames) and read scalar floating-point arguments from X2 instead
of AAPCS64 V0. Rust now decodes the low register words, reads/writes one word
for a supported scalar or four for border color, preflights generated-name
outputs, manages the set of guest-generated shared names and filters deletion
of a non-guest object. Native caps/values remain driver-validated; ordinary
errors remain consumable by glGetError in the actual context, whereas invalid
guest memory is a failed dispatch. No host pointer is exposed to the guest.
Native share-group teardown retires remaining real resources.

## Local observation

Build the separate Linux target against the runtime with the same dependencies
used by the normal host (the full graphical smoke requires a visible window):

```sh
cmake --build <native-build-dir> --target ArmrNativeGlesSamplerSmoke
SDL_VIDEODRIVER=offscreen ISOMR_ALLOW_SOFTWARE_GLES=1 LIBGL_ALWAYS_SOFTWARE=1 \
    MESA_SHADER_CACHE_DISABLE=true <native-build-dir>/ArmrNativeGlesSamplerSmoke
```

Repeat the same invocation with `MESA_GLES_VERSION_OVERRIDE=3.0` and
`MESA_GLES_VERSION_OVERRIDE=2.0` for older-profile observations.

At migration M, the compiled native bridge and Rust sampler module linked with
the restored L-derived runtime support archive were exercised against actual
Mesa 25.0.7-2+deb13u1 llvmpipe. All fourteen GLES3.2 imports were resolved and
called; the ES3.0 profile resolved the ten core imports and refused the four
newer ones without changing output; ES2.0 explicitly refused the unsupported
sampler APIs. A real fragment shader on a red/blue texture gave nearest
RGBA(255,0,0,255) and sampler-overridden linear RGBA(191,0,64,255) on both
supported profiles. Unbinding restored the original pixel. The secondary
context began unbound, resolved the shared name, bound its own sampler, and
deleted an object whose original owner's reference remained live until
unbinding. Scalar V0 and vector widths, signed/unsigned/float border values,
canaries, invalid arguments, invalid guest memory and foreign-object deletion
refusal were observed. The unsupported-profile invocation is a refusal check,
not a rendering pass.

These observations are from software EGL, not Windows ANGLE, physical GPUs,
commercial games, or a full GLES conformance run. No FPS gain is claimed.
