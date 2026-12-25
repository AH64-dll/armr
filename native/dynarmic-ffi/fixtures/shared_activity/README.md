# Two-DSO NativeActivity control

Use a caller-supplied verified AOSP `native_activity.h` (pinned by
`crates/armr-android/fixtures/activity-abi/build.py`), Clang and LLD. No network,
SDK, account or external Android application is needed.

```sh
python3 native/dynarmic-ffi/fixtures/shared_activity/build.py \
  --fixture-source fixtures/migration/native-activity \
  --base-builder crates/armr-android/fixtures/activity-abi/build.py \
  --native-header /path/to/native_activity.h --clang /path/to/clang --lld /path/to/ld.lld \
  --out /new/output/directory
```

The original activity implementation lives in `libarmrfixture.so`. The root
exports `ANativeActivity_onCreate` and calls the dependency via an AArch64 ELF
PLT relocation; it does not reimplement the renderer or callbacks. Use the two
exact filenames as an approved in-memory catalog with the original 17
fixture-only HLE imports. Every callback PC should be verified against the
authentic loaded module regions, not merely a fixed numeric window. This
synthetic pair is not a signed app, new runtime release or a Google service.

Add `--with-jni` and choose a separate (new) output directory to compile the
original project-authored `jni_lifecycle.c` oracle instead of the CPU-window
sample. The root now exports both `JNI_OnLoad` and `ANativeActivity_onCreate`;
each is a real PLT call into the dependency. In the latter, JNI_OnLoad uses the
actual guest JavaVM GetEnv and JNIEnv GetVersion slots. The activity then reads
its actual JNI environment and class, calls FindClass/GetObjectClass and string
APIs, and produces the four saved bytes `JNI!` only on success. This variant
does not draw a frame; the original two-DSO drawing fixture is unchanged.
