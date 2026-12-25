#!/bin/sh
# Build first-party source into a private, compile-time embedded guest only.
# No arbitrary APK or ELF input, installation, downloads or actual desktop.
set -eu
: "${ARMR_JIT_LIB:?pinned native Dynarmic library directory}"
: "${ARMR_NATIVE_ACTIVITY_HEADER:?pinned AOSP native_activity.h}"
: "${AARCH64_CLANG:?pinned freestanding Clang executable}"
: "${AARCH64_LLD:?matching LLD executable}"
: "${EGL_HEADERS:?Khronos include root}"
here=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
repo=$(CDPATH= cd -- "$here"/../.. && pwd)
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
python3 "$repo/crates/armr-android/fixtures/activity-abi/build.py"   --source-dir "$here/fixtures/shared-activity" --native-header "$ARMR_NATIVE_ACTIVITY_HEADER"   --clang "$AARCH64_CLANG" --lld "$AARCH64_LLD" --egl-headers "$EGL_HEADERS" --out "$build/activity.so"
for s in armr_angle armr_egl_session armr_gles_scalar armr_gles_draw armr_gles_info; do
  ${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -I"$here" -c "$here/$s.c" -o "$build/$s.o"
done
printf %s ARMR-FILE!!! > "$build/fixture.txt"
export ARMR_SHARED_MEDIA_ELF="$build/activity.so" ARMR_SHARED_MEDIA_FILE="$build/fixture.txt"
export LD_LIBRARY_PATH="$ARMR_JIT_LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export RUSTFLAGS="${RUSTFLAGS:-} -L native=$ARMR_JIT_LIB"
cargo rustc --locked --offline --manifest-path "$here/fixtures/shared-activity/Cargo.toml" --target-dir "$build/target" --     -Clink-arg="$build/armr_angle.o" -Clink-arg="$build/armr_egl_session.o" -Clink-arg="$build/armr_gles_scalar.o" -Clink-arg="$build/armr_gles_draw.o" -Clink-arg="$build/armr_gles_info.o"     -Clink-arg="${EGL_LINK:--lEGL}" -Clink-arg="${GLES_LINK:--lGLESv2}"
"$build/target/debug/armr-owned-shared-media-canary"
