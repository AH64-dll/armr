#!/bin/sh
# Owned synthetic input only. ARMR_JIT_LIB names the directory containing the
# verified pinned libarmr_dynarmic_owned.so; nothing is downloaded automatically.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")"/.. && pwd)
: "${ARMR_JIT_LIB:?set directory containing build of pinned Dynarmic adapter}"
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
${AARCH64_AS:-aarch64-linux-gnu-as} -o "$build/scene.o" "$here/fixtures/guest/scene.S"
${AARCH64_LD:-aarch64-linux-gnu-ld} -shared --hash-style=sysv -z separate-code -z noexecstack -o "$build/scene.so" "$build/scene.o"
for s in armr_angle armr_egl_session armr_gles_scalar armr_gles_draw armr_gles_info; do
  ${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -I"$here" -c "$here/$s.c" -o "$build/$s.o"
done
export LD_LIBRARY_PATH="$ARMR_JIT_LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export RUSTFLAGS="${RUSTFLAGS:-} -L native=$ARMR_JIT_LIB"
cargo rustc --bin armr-guest-gles-check --locked --offline --manifest-path "$here/fixtures/guest/Cargo.toml" --target-dir "$build/target" -- \
    -Clink-arg="$build/armr_angle.o" -Clink-arg="$build/armr_egl_session.o" -Clink-arg="$build/armr_gles_scalar.o" -Clink-arg="$build/armr_gles_draw.o" -Clink-arg="$build/armr_gles_info.o" \
    -Clink-arg="${EGL_LINK:--lEGL}" -Clink-arg="${GLES_LINK:--lGLESv2}"
"$build/target/debug/armr-guest-gles-check" "$build/scene.so"

if [ "${ARMR_CHECK_EGL_LIFECYCLE:-0}" = 1 ]; then
  repo=$(CDPATH= cd -- "$here"/../.. && pwd)
  # Compile the same source as QA's NativeActivity EGL variant, using a
  # freestanding ARM64 C compiler and public Khronos declarations. No APK or
  # proprietary components are needed for this single guest scene.
  cargo rustc --bin armr-guest-egl-lifecycle --locked --offline --manifest-path "$here/fixtures/guest/Cargo.toml" --target-dir "$build/target" -- \
    -Clink-arg="$build/armr_angle.o" -Clink-arg="$build/armr_egl_session.o" -Clink-arg="$build/armr_gles_scalar.o" -Clink-arg="$build/armr_gles_draw.o" -Clink-arg="$build/armr_gles_info.o" \
    -Clink-arg="${EGL_LINK:--lEGL}" -Clink-arg="${GLES_LINK:--lGLESv2}"
  cargo build --bin armr-guest-input --locked --offline --manifest-path "$here/fixtures/guest/Cargo.toml" --target-dir "$build/target"
  ${AARCH64_CC:-aarch64-linux-gnu-gcc} ${GUEST_CPPFLAGS:-} -ffreestanding -fPIC -fno-builtin -fno-stack-protector -Os -S -o "$build/input.S" "$here/fixtures/guest/input.c"
  ${AARCH64_AS:-aarch64-linux-gnu-as} -o "$build/input.o" "$build/input.S"
  ${AARCH64_LD:-aarch64-linux-gnu-ld} -shared --hash-style=sysv -z separate-code -z noexecstack -o "$build/input.so" "$build/input.o"
  "$build/target/debug/armr-guest-input" "$build/input.so"
  for scene in lifecycle triangle texture indices uniforms framebuffer mips state reflect eglcontrol copy vao instanced; do
    ${AARCH64_CC:-aarch64-linux-gnu-gcc} ${GUEST_CPPFLAGS:-} -ffreestanding -fPIC -fno-builtin -fno-stack-protector -Os \
      -DEGL_NO_PLATFORM_SPECIFIC_TYPES -I"$repo/fixtures/migration/native-activity" \
      -S -o "$build/$scene.S" "$here/fixtures/guest/$scene.c"
    ${AARCH64_AS:-aarch64-linux-gnu-as} -o "$build/$scene.o" "$build/$scene.S"
    ${AARCH64_LD:-aarch64-linux-gnu-ld} -shared --hash-style=sysv -z separate-code -z noexecstack -o "$build/$scene.so" "$build/$scene.o"
    "$build/target/debug/armr-guest-egl-lifecycle" "$build/$scene.so" "$scene"
  done
fi
