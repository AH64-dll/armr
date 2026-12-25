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
for s in armr_angle armr_egl_session armr_gles_scalar; do
  ${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -I"$here" -c "$here/$s.c" -o "$build/$s.o"
done
export LD_LIBRARY_PATH="$ARMR_JIT_LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export RUSTFLAGS="${RUSTFLAGS:-} -L native=$ARMR_JIT_LIB"
cargo rustc --locked --offline --manifest-path "$here/fixtures/guest/Cargo.toml" --target-dir "$build/target" -- \
    -Clink-arg="$build/armr_angle.o" -Clink-arg="$build/armr_egl_session.o" -Clink-arg="$build/armr_gles_scalar.o" \
    -Clink-arg="${EGL_LINK:--lEGL}" -Clink-arg="${GLES_LINK:--lGLESv2}"
"$build/target/debug/armr-guest-gles-check" "$build/scene.so"
