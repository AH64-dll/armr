# Actual desktop Java field and reflection bridge

This separately selected **desktop** JVM probe uses the project-authored
`java-stubs/isomr/Probe.java` class and a genuine AArch64 shared library.
It is not the Android compatibility VM, an ART implementation, a DEX
interpreter or an Android app entrypoint. It does not confer authority on
arbitrary app DEX fields or execute guest-supplied Java bytecode in the
host JVM.

Build with the existing pinned NDK, host toolchain and a genuine desktop
JDK. From the repository root, with a previously configured native Ninja
build and an NDK r27d directory:

```sh
mkdir -p /tmp/armr-desktop-fields
"$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang" \
  -O2 -fPIC -fno-stack-protector -shared -nostdlib \
  -Wl,--no-undefined,--hash-style=both,-soname,libarmrdesktopfields.so \
  -Wall -Wextra -Werror fixtures/migration/desktop-fields/guest.c \
  -o /tmp/armr-desktop-fields/libarmrdesktopfields.so
cmake --build /path/to/host-build --target ArmrGuestJniDesktopSmoke
LD_PRELOAD="$JAVA_HOME/lib/libjsig.so" \
  JAVA_TOOL_OPTIONS=-Xcheck:jni SDL_VIDEODRIVER=offscreen \
  LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1 \
  /path/to/host-build/ArmrGuestJniDesktopSmoke \
  "$JAVA_HOME/lib/server/libjvm.so" /path/to/host-build/java-classes \
  /tmp/armr-desktop-fields/libarmrdesktopfields.so
```

On Linux, use the same JDK’s genuine libjsig for supported HotSpot/Dynarmic signal chaining. The first checked run without it passed field behavior but reported a SIGSEGV handler replacement; the chained run passed without that warning. Do not bundle another JDK’s libjsig or modify process-global settings.

Use only a trusted explicit JDK library and the authored demonstration
classpath. CMake compiles the Java class. JNI lookup requires public fields
actually declared by the system application class loader's class. A
different class, inherited field, boot/platform class, private field or
final-field write is not admitted by this bounded bridge. Reference
values are actual JVM references with type/attachment checks, not guest
addresses or a guessed value. Reflection roundtrips only a known member
with actual matching Java reflection identity. Method/Constructor and
Field are distinct kinds; an arbitrary externally acquired reflective
object is not authority to access a new member.

The actual guest uses the ordinary JNI function table for all primitive
widths including separate V0 single/double values, instance/static object
identity, null, final read and missing-field exception. Actual Java
`fieldState()` independently inspects every mutation. Both VM-local and
global reflected references use genuine host JNI results, with explicit
cleanup. The ordinary compatibility path continues to refuse unsupported
managed fields and methods rather than fabricate state.

`DefineClass` intentionally remains unavailable; loading arbitrary
guest-supplied JVM bytecode is not a safe substitute for isolated managed
Android execution. The desktop smoke also retains its previous limited
constructor and zero-argument real object/void execution policies.

The optional packaged `Run-Desktop-Fields.sh /absolute/JDK` was tried
from a clean Unicode extraction. The independent real Java launcher also
failed on the specific emoji-containing absolute classpath with
`Error decoding percent encoded characters`. The package wrapper creates
a private temporary ASCII directory containing only the authored Probe.class
and removes it on exit; the actual native executable and guest ELF still
load from the Unicode package. The same JDK's actual libjsig is required
only for the independent desktop demonstration, not the native Android
compatibility app.
