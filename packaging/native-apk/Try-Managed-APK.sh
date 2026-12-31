#!/bin/sh
# Bounded DEX-only Activity. Optional software View window/capture; does not use the native game renderer.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
usage() {
 printf '%s\n' "Prepare (does not execute): $0 prepare owned.apk NEW_DIRECTORY" "Run: $0 run --trusted-owned-apk DIRECTORY [--int-extra KEY VALUE] [--tap X Y] [--type-text ASCII] [--backspace] [--show-view | --interact] [--capture-view NEW.bmp]" >&2
 exit 2
}
case ${1:-} in
 prepare)
   [ "$#" -eq 3 ] || usage
   exec "$root/bin/armr" prepare-managed --trusted-owned-apk "$2" "$3" ;;
 run)
   [ "$#" -ge 3 ] && [ "$2" = --trusted-owned-apk ] || usage
   ARMR_HOME=$(CDPATH= cd -- "$3" && pwd -P); export ARMR_HOME; shift 3
   exec "$root/bin/armr" run app --wait --trusted-owned-apk "$@" ;;
 *) usage ;;
esac
