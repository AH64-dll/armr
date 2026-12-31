#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
case "$#" in 0) flag=1 ;;1) case "$1" in 0|1) flag=$1 ;; *) echo 'Use 1 (finish) or 0 (stay created)' >&2; exit 2;; esac ;; *) exit 2;; esac
# Private packaged demo library; never replace a prior installation.
export ARMR_HOME="$root/library"
if [ ! -f "$ARMR_HOME/imported/afterglow/base.apk" ]; then
 "$root/bin/armr" import afterglow "$root/demo/afterglow.apk"
fi
exec "$root/bin/armr" run afterglow --wait --trusted-owned-apk --int-extra close "$flag"
