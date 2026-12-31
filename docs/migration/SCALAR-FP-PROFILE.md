# CQ: ABI-aware cost reduction for two real native imports

A capture of the unmodified Android raylib Waving Cubes app identified 232,875
fmodf and 77,625 sinf calls. Both returned one scalar in the AArch64 floating
point register V0. The old Dynarmic host marshalled almost the entire register
file for these calls, regardless of the actual Rust implementation's needs.

Only these two Rust import definitions annotate their trusted argument shapes,
one and two lanes respectively. The same registry, argument journal, Rust
implementation, error handling and process-cancellation still run. Any
decorator disables the optimization and all other imports use the original
general ABI. No game source, tick rate, resolution or rendering backend was
changed. The optimization is not a general instruction-translator speedup.

## Two measurements, two conclusions

* **Targeted ARM64 diagnostic:** 65,536 calls to each actual shared-library
  import; monotonic time inside the guest. One warmup pair, then four
  counterbalanced before/after pairs in the same installed app. Median fell
  **34.91 → 18.26 ms**, all four pairs improving. All 10 runs reported 416
  app checks, including signed zero; combined float checksum 459f4dfe
  throughout. This is the cost of this workload, not game FPS.
* **Independent unchanged game:** same upstream Waving Cubes Android APK, all
  3,375 cubes, Linux offscreen software EGL, 10-second presentation window per
  run. Baseline→candidate frame counts by pair: **43→42, 36→37, 35→41,
  36→32**. Median 36→39, but gains split two/two. **No reliable gameplay
  speedup demonstrated.** Every run rendered, closed the window, completed
  orderly guest destruction, and returned to Ready. No GPU hardware,
  commercial title, native Windows test, or Google-service claim.

## Reproduce

For the independent app, use two unpacked Linux packages and a new output folder:

    python3 examples/waving_cubes/compare_hosts.py --baseline /path/to/CP --candidate /path/to/CQ --out /new/output --seconds 10

For the diagnostic, clone the source into a fresh scratch checkout; apply
examples/waving_cubes/perf/scalar-loop.patch with git apply and build using
the NDK with python3 tests/game/build.py. Use the shipped testgame profile,
armr import testgame <path/to/built/testgame.apk>, and armr run testgame --wait
for each host. Compare the SCALAR-FP-WORKLOAD log, with a warmup and the
orders used in scalar-loop.json. Don't patch the independent Waving Cubes APK.

Raw measurements, APK/host identifiers, and reproducible workload patch are
in examples/waving_cubes/perf. The trial Linux host in the end-to-end record
was not stripped; packages strip debug symbols after the trial. No production
APK or system image is distributed in this benchmark.
