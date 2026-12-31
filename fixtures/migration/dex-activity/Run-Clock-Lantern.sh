#!/bin/sh
# Optional estimate in seconds, for contrasting the current and stale-clock branches.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
if [ "$#" -gt 1 ]; then echo "Usage: ./Run-Clock-Lantern.sh [epoch-seconds]" >&2; exit 2; fi
if [ ! -f "$root/tests/game/imported/clock/base.apk" ]; then
    "$root/armr.sh" import clock "$root/examples/managed_lantern/clock.apk"
fi
exec "$root/armr.sh" run clock --trusted-owned-apk --int-extra epoch "${1:-$(date +%s)}"
