#!/bin/sh
set -eu
: "${ARMR_JIT_LIB:?set directory containing pinned Dynarmic shared library}"
: "${OPENSL_HEADERS:?set directory containing AOSP SLES/ headers (see README)}"
: "${AARCH64_CLANG:?set path to Android-capable clang}"
: "${AARCH64_LLD:?set path to ld.lld}"
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
(cd "$OPENSL_HEADERS" && sha256sum -c "$here/headers.sha256")
build=$(mktemp -d); trap 'rm -rf -- "$build"' EXIT
# The public Android OpenSL header forward-declares one optional Java proxy
# method using jobject. No Java functions called or vtable slots implemented.
printf 'typedef void *jobject;\n' > "$build/jni.h"
"$AARCH64_CLANG" --target=aarch64-linux-android26 -ffreestanding -nostdinc -I"$build" -I"$OPENSL_HEADERS" -O1 -fPIC -fno-stack-protector -fno-builtin -fno-vectorize -fno-slp-vectorize -Werror -Wall -Wextra -fvisibility=hidden -c "$here/scene.c" -o "$build/guest.o"
"$AARCH64_LLD" -shared --hash-style=sysv -z max-page-size=4096 -soname libarmrsilence.so "$build/guest.o" -o "$build/guest.so"
export LD_LIBRARY_PATH="$ARMR_JIT_LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" RUSTFLAGS="${RUSTFLAGS:-} -L native=$ARMR_JIT_LIB"
cargo run --offline --locked --manifest-path "$here/Cargo.toml" --target-dir "$build/target" -- "$build/guest.so"
