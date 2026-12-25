#!/bin/sh
# Build only. Do not start a display server or install anything.
set -eu
: "${ARMR_JIT_LIB:?directory with pinned libarmr_dynarmic_owned.so}"
if [ "$#" != 1 ]; then echo "Usage: $0 /path/to/private-output" >&2; exit 2; fi
here=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
mkdir -p -- "$1"
out=$(CDPATH= cd -- "$1" && pwd)
cmake -S "$here" -B "$out/native" -DARMR_BUILD_DESKTOP_HOST=ON -DCMAKE_BUILD_TYPE=Release
cmake --build "$out/native" --parallel 2
export RUSTFLAGS="${RUSTFLAGS:-} -L native=$ARMR_JIT_LIB"
cargo rustc --locked --manifest-path "$here/activity/Cargo.toml" --target-dir "$out/cargo" --features desktop --release --bin desktop -- \
    "-Clink-arg=$out/native/libarmr_angle_ffi.a" "-Clink-arg=${EGL_LINK:--lEGL}" "-Clink-arg=${GLES_LINK:--lGLESv2}" "-Clink-arg=${X11_LINK:--lX11}"
printf 'Built %s/cargo/release/desktop. Keep the pinned Dynarmic library on the trusted loader path at run time.\n' "$out"
