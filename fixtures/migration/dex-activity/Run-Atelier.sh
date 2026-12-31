#!/bin/sh
# Explicitly run the included, locally owned headless Android Activity.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
if [ "$#" -gt 1 ]; then echo 'Usage: ./Run-Atelier.sh [ar|ar-EG|other ll-RR]' >&2; exit 2; fi
if [ "$#" -eq 1 ]; then export ARMR_RESOURCE_LOCALE="$1"; fi
if [ ! -f "$root/tests/game/imported/atelier/base.apk" ]; then
    "$root/armr.sh" import atelier "$root/examples/managed_lantern/atelier.apk"
fi
exec "$root/armr.sh" run atelier --wait --trusted-owned-apk
