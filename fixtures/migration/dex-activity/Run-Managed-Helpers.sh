#!/bin/sh
# Route integer input through recursive and overloaded app-defined methods.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
case "$#" in
    0) set --;;
    1) set -- --int-extra rounds "$1";;
    *) echo 'Usage: ./Run-Managed-Helpers.sh [number-of-rounds]' >&2; exit 2;;
esac
exec "$root/armr.sh" run-owned-dex --trusted-owned-apk "$root/examples/managed_lantern/paper-helpers.apk" "$@"
