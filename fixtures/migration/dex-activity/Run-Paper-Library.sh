#!/bin/sh
# Import the bundled owned APK once; never replace an existing installation.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
if [ "$#" -gt 1 ]; then echo 'Usage: ./Run-Paper-Library.sh [rounds]' >&2; exit 2; fi
if [ ! -f "$root/tests/game/imported/paper/base.apk" ]; then
    "$root/armr.sh" import paper "$root/examples/managed_lantern/paper-helpers.apk"
fi
if [ "$#" -eq 1 ]; then set -- --int-extra rounds "$1"; fi
exec "$root/armr.sh" run paper --trusted-owned-apk "$@"
