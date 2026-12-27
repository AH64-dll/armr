#!/bin/sh
# Produces ONLY the owned test ELF in the given directory. The temporary
# provider defines versioned link-time symbols and is never executed.
set -eu
if [ "$#" != 1 ]; then echo "usage: build.sh OUTPUT-DIRECTORY" >&2; exit 2; fi
src=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
mkdir -p "$1"
out=$(CDPATH='' cd -- "$1" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
as=${AARCH64_AS:-aarch64-linux-gnu-as}
ld=${AARCH64_LD:-aarch64-linux-gnu-ld}
awk '$1=="bl" && $2 ~ /^AAudio/ { print $2 }' "$src/guest.S" | sort -u > "$tmp/symbols"
{
    echo ".text"
    while IFS= read -r n; do printf '.global %s\n.type %s,%%function\n%s:\n ret\n' "$n" "$n" "$n"; done < "$tmp/symbols"
} > "$tmp/imports.S"
{ echo "LIBAAUDIO { global:"; sed 's/$/;/' "$tmp/symbols"; echo 'local: *; };'; } > "$tmp/exports.map"
"$as" "$tmp/imports.S" -o "$tmp/imports.o"
"$ld" -shared -soname libaaudio.so --version-script="$tmp/exports.map" "$tmp/imports.o" -o "$tmp/libaaudio.so"
"$as" "$src/guest.S" -o "$tmp/guest.o"
"$ld" -shared -e guest_aaudio_play -z now --hash-style=sysv -soname libowned_aaudio.so "$tmp/guest.o" -L"$tmp" --no-as-needed -l:libaaudio.so -o "$out/libowned_aaudio.so"
