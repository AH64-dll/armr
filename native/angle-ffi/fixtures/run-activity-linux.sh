#!/bin/sh
# Run an owned private staged **EGL variant** owned NativeActivity APK using
# the opt-in driver. See activity/README.md for the pinned source/build recipe.
set -eu
: "${ARMR_JIT_LIB:?set path to pinned libarmr_dynarmic_owned.so}"
if [ "$#" != 1 ]; then echo "Usage: $0 /path/to/fresh-owned-stage" >&2; exit 2; fi
here=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
for s in armr_angle armr_egl_session armr_gles_scalar armr_gles_draw armr_gles_info; do
  ${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -I"$here" -c "$here/$s.c" -o "$build/$s.o"
done
export LD_LIBRARY_PATH="$ARMR_JIT_LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export RUSTFLAGS="${RUSTFLAGS:-} -L native=$ARMR_JIT_LIB"
cargo rustc --bin fixture --locked --offline --manifest-path "$here/activity/Cargo.toml" --target-dir "$build/target" -- \
    -Clink-arg="$build/armr_angle.o" -Clink-arg="$build/armr_egl_session.o" -Clink-arg="$build/armr_gles_scalar.o" -Clink-arg="$build/armr_gles_draw.o" -Clink-arg="$build/armr_gles_info.o" \
    -Clink-arg="${EGL_LINK:--lEGL}" -Clink-arg="${GLES_LINK:--lGLESv2}"
"$build/target/debug/fixture" "$1"
