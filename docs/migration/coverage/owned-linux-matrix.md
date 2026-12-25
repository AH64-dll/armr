# Reproducible scoped owned-stage matrix on native Linux

This is a **source-owned synthetic verification utility**, not a release, APK
player, OS sandbox, actual physical-device benchmark or Stage A completion.
It consumes only the original pinned test variants already in the project
and never installs or runs third-party APKs. The original C++ default and
existing installations remain unchanged.

Run on native x86-64 Linux from a clean trusted reviewed ARMR checkout. Requires
Python 3.11+, Git, an installed Rust 1.85.1 toolchain and complete local locked
Cargo dependency cache; a verified source-built Dynarmic bridge, the pinned
AOSP `native_activity.h`, the matching local AArch64 Clang/LLD and Khronos
EGL/GLES2 headers. The existing offscreen C/Rust adapter also needs a trusted
native C compiler and EGL/GLES runtime libraries. Nothing downloads or installs
automatically. Keep the output parent directory private and writable, outside
the source checkout, with room for clean builds.

```sh
python3 xtask/verify_owned_linux.py \
  --checkout . --out /path/to/private/fresh-armr-verification \
  --trusted-wrapper /path/to/libarmr_dynarmic_owned.so \
  --wrapper-sha256 <digest-of-the-trusted-source-built-bridge> \
  --native-header /path/to/native_activity.h \
  --clang /path/to/clang --lld /path/to/ld.lld \
  --egl-headers /path/to/public/khronos/include
```

Supply `--tool-lib-dir` for each explicitly trusted local compiler/runtime
library directory if required. Nonstandard EGL library names can be specified
as `--egl-link=-l:libEGL.so.1 --gles-link=-l:libGLESv2.so.2`. The existing
offscreen helper requires C compiler and EGL include paths without whitespace.
If the offscreen runtime is not available, explicit `--skip-offscreen-egl`
still builds the original EGL fixture and checks its classification/refusal
from the headless route, but marks actual rendering **NOT RUN**. Header
availability is still required to build the exact EGL guest. Do not change
fixture pins or use substitute bytes to pass the gate.

On later checkpoints with the exact Java InputStream fixture and root route,
pass `--with-java-streams` to include its seventh, separately digest-pinned
variant and the corresponding direct/supervised and boundary checks. Earlier
six-route checkpoints remain supported without this explicit option.

The script archives the clean exact Git commit into the fresh directory,
copies and verifies the trusted bridge, builds the locked Rust workspace and
CLI offline, independently compiles the six (or seven with the explicit option) exact ARM64 fixtures (including
the graph helper), creates local unsigned packages, and runs actual staging,
classification, direct/supervised root routes and refusal tests. It checks
metadata, bare guest, package, profile, compatibility and staged boundaries.
When not explicitly skipped, the existing offscreen EGL adapter verifies three
actual rendered frames, 768 exact expected pixels, save/recreation and healthy
teardown. The direct-child checks do not certify isolation or whole process
tree retirement, and the offscreen adapter does not certify visible desktop,
physical GPU, audio or input hardware.

Read `RESULT.json` for the actual source SHA/tree, native bridge and freshly
built CLI digests, original fixture/package hashes, per-step status, and logs.
A failed test or digest leaves `INCOMPLETE` and visible failure logs; existing
outputs are never overwritten. A successful scoped run writes `COMPLETE`,
removes `INCOMPLETE`, and records any explicitly NOT RUN route. Neither the
marker nor the supplied bridge digest is an authentication or release
signature. This script does not verify Android signer identity, general APK
admission, arbitrary apps, real GMS, native Windows or comparative production
performance. Use the separate native Windows and actual device checklist in
[USER-SMOKE.md](../USER-SMOKE.md).

## Independent script validation

On Linux with the restored pinned Rust 1.85.1 toolchain, Clang 19.1.7,
matching LLD/header and the byte-identical rebuilt native bridge
`6c88aac21a9c8d758661339c8f353789a6db3cb85d3b445b3341bc54f1949a9e`, the
utility actually archived exact integrated app source
`4acb3116aa76953a18e85b55e53b75ef3877e49e` (tree
`9392544b395269986e271196a9a36eaf402b9bba`).
All 38 steps completed including real software Mesa offscreen execution,
six exact fixture/package builds, 72 classification tests, ten genuine
unified direct/supervised runs and 33 explicit unified refusals. Fresh CLI
digest `9db9d3e0d053638f38a144f5fc2ced0f4915b777d7dc8b014913b0e02dea9f9c`.
Wrong wrapper hash and a preexisting directory were independently refused
before changing output; a deliberate failed synthetic compiler command left
INCOMPLETE with failure log and no COMPLETE or success receipt. No offscreen
skip was required in this run. Native Windows and physical-device acceptance
remain separate.

The optional seventh variant was then independently run on exact combined
C14 source `82fb108b5a783b3064f108e4bac924244086a0e6` (tree
`de38753f7bf62b78069c11e52fe084c5c0b378d4`) with the same trusted local
toolchain and native bridge. All 42 steps completed, 183 default and 227
all-feature native Linux tests passed with zero failures/ignored tests,
strict Linux lint passed, all seven original ELF/package digests matched
their scoped inputs. Actual Java-streams fixture ELF
`77e7ebdb4d858179c41573d071253bfa674b507bb66102aff2296d91e3f3a9f2`,
unsigned package
`198494342cafb3ac0a32be9f28e75fd484083f32ec5140786ece9e0df1cf42b8`,
one genuine plus 24 pre-entry and 2 root trust/supervised controls passed.
Classifier 84 (17 exact scoped results, 67 refusals), unified 12 genuine
direct/supervised runs and 38 explicit refusals, real staged software EGL
768 exact pixels and healthy exit all passed. Fresh CLI SHA-256
`9ae3627c54df4a5ec2ca3496f124332cedd6fb14052b95fcfaed735fd9211d7f`.
This remains an owned Linux software fixture matrix, not Windows/device
or general application acceptance.
