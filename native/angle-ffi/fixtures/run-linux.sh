#!/bin/sh
# Requires a C compiler, rustc, EGL/GLES development headers + libraries and
# an actual EGL display (Mesa surfaceless accepted; does not establish WSI).
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")"/.. && pwd)
repo=$(CDPATH= cd -- "$here"/../.. && pwd)
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -I"$here" -c "$here/armr_angle.c" -o "$build/adapter.o"
${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -I"$here" -c "$here/armr_egl_session.c" -o "$build/session.o"
${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -I"$here" -c "$here/armr_gles_scalar.c" -o "$build/scalar.o"
${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -I"$here" -c "$here/armr_gles_draw.c" -o "$build/draw.o"
${CC:-cc} ${CPPFLAGS:-} ${CFLAGS:-} -std=c11 -Wall -Wextra -Werror -c "$here/fixtures/pbuffer.c" -o "$build/fixture.o"
rustc --edition=2021 -Dwarnings --crate-name armr_gfx --crate-type=rlib "$repo/crates/armr-gfx/src/lib.rs" -o "$build/libarmr_gfx.rlib"
rustc --edition=2021 -Dwarnings "$here/fixtures/pbuffer.rs" --extern armr_gfx="$build/libarmr_gfx.rlib" \
    -Clink-arg="$build/adapter.o" -Clink-arg="$build/session.o" -Clink-arg="$build/scalar.o" -Clink-arg="$build/fixture.o" -Clink-arg="$build/draw.o" -Clink-arg="${EGL_LINK:--lEGL}" -Clink-arg="${GLES_LINK:--lGLESv2}" -o "$build/pbuffer"
EGL_PLATFORM=${EGL_PLATFORM:-surfaceless} "$build/pbuffer"
