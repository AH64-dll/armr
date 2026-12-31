#!/bin/sh
# Preserve any existing user import; never force-update the library.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
if [ "$#" -gt 1 ]; then echo 'Usage: ./Run-Prism-Lantern.sh [integer rounds]' >&2; exit 2; fi
if [ ! -f "$root/tests/game/imported/prism/base.apk" ]; then
    "$root/armr.sh" import prism "$root/examples/managed_lantern/prism-family.apk"
fi
if [ "$#" -eq 1 ]; then set -- --int-extra rounds "$1"; fi
exec "$root/armr.sh" run prism --trusted-owned-apk "$@"
