# NativeActivity with startup TLS, a later DSO and actual JNI callbacks

This is an original fixture, not an Android application download. Build with an
explicit checked Clang/LLD and original AOSP header:

```sh
python3 native/dynarmic-ffi/fixtures/activity_loader/build.py \
  --clang /path/to/clang --lld /path/to/ld.lld \
  --native-header /path/to/native_activity.h \
  --subset crates/armr-android/fixtures/activity-abi/subset.h \
  --out /new/output
```

The exact, authorized in-memory catalog contains four files:

* libarmrfixture.so — NativeActivity root; startup dependency is the provider.
* libarmrload-provider.so — initial-exec static TLS and a real constructor /
  destructor.
* libarmrload-late.so — no PT_TLS; loaded by the root's actual onCreate. Its
  generated AArch64 code uses the provider's existing TLS and implements
  the NativeActivity save callback.
* libarmrload-newtls.so — explicit refusal test. This later DSO owns PT_TLS,
  which cannot enlarge the startup layout and therefore must be refused.

The loader grants the six exact libdl import addresses; the generated
declaration-only libdl.so is not an output or an approved file. All other
imports are resolved only through the NativeActivity/JNI/Bionic host's existing
owned adapters.

The provider and root startup constructors verify their original initialized
TLS values, real guest self/dependency dlopen and dlsym, and correct startup
ordering. JNI_OnLoad calls actual JavaVM GetEnv and JNIEnv GetVersion. Native
activity creation invokes a late DSO constructor that recursively opens itself,
calls real guest dladdr and three phdr callbacks, and checks TLS module data,
late no-TLS fields and preservation of the caller's stack. The root confirms
known-but-unsupported late TLS and missing-name error refusal; the activity
records the actual late module save function in its callback table.

The callback obtains live JNIEnv class references and verifies the activity's
identity before allocating saved bytes. Native fixture acceptance is:

* First activity session: bytes 4c 44 52 2f 08 01.
* Fresh complete process using those bytes: bytes 4c 44 52 2f 08 02.
* Explicit normal destroy, JNI_OnUnload and reverse late→root→provider dtor
  sequence frees all three guest allocations. A prematurely skipped constructor,
  callback or finalizer leaves a refusal/leak, never a synthetic success.
* Omitting the startup provider refuses graph creation. Omitting the late DSO
  refuses the requested workflow and must not produce the six saved bytes.

This tests only the original fixture with the declared imports. Arbitrary APK
admission, full Android dynamic TLS, real hardware, Google services and native
Windows execution remain separate gates.
