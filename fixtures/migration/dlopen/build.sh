#!/bin/sh
# No SDK or third-party binary inputs. Outputs only in a new directory.
set -eu
if [ "$#" -ne 1 ]; then echo 'Usage: sh build.sh /new/output-directory' >&2; exit 2; fi
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
mkdir -- "$1"
d=$(CDPATH= cd -- "$1" && pwd)
linkdir=$(mktemp -d)
trap 'rm -rf -- "$linkdir"' EXIT
"${AARCH64_AS:-aarch64-linux-gnu-as}" -o "$linkdir/decl.o" "$here/link_symbols.S"
"${AARCH64_LD:-aarch64-linux-gnu-ld}" -shared --hash-style=sysv -soname libdl.so -z noexecstack -o "$linkdir/libdl.so" "$linkdir/decl.o"
"${AARCH64_AS:-aarch64-linux-gnu-as}" -o "$linkdir/root.o" "$here/root.S"
"${AARCH64_LD:-aarch64-linux-gnu-ld}" -shared --hash-style=sysv -e fixture_main -z separate-code -z noexecstack --no-as-needed -L "$linkdir" -o "$d/root.so" "$linkdir/root.o" -ldl
python3 "$here/../bare_guest_init.py" "$d/plugin.so"
printf '%s\n' 'Owned root and plugin produced. Link-only libdl stub stays temporary; no host libdl used.'
