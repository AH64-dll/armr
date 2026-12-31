#!/bin/sh
# Installed beside armr.sh. Explicit opt-in for this included, original APK.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
exec "$root/armr.sh" run-owned-dex --trusted-owned-apk "$root/examples/managed_lantern/paper-lantern.apk"
