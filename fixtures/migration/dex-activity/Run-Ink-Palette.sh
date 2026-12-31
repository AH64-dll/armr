#!/bin/sh
# Import the bundled owned APK once; never replace an existing installation.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
if [ "$#" -gt 1 ]; then echo 'Usage: ./Run-Ink-Palette.sh [count]' >&2; exit 2; fi
if [ ! -f "$root/tests/game/imported/ink/base.apk" ]; then
    "$root/armr.sh" import ink "$root/examples/managed_lantern/ink.apk"
fi
if [ "$#" -eq 1 ]; then set -- --int-extra count "$1"; fi
exec "$root/armr.sh" run ink --trusted-owned-apk "$@"
