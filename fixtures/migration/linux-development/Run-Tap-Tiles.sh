#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
usage() { echo "Usage: $0 [--headless [move 1..9]]" >&2; exit 2; }
# A real desktop session must never inherit a scripted test move or frame cap.
unset ARMR_TAPTILES_MOVE ARMR_TAPTILES_FRAMES
mode=desktop
if [ "$#" -ne 0 ]; then
    [ "$1" = "--headless" ] && [ "$#" -le 2 ] || usage
    mode=headless
    export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
    . "$ROOT/headless-alsa.sh"
    armr_headless_alsa "$ROOT/demo/asound-null.conf"
    export ARMR_TAPTILES_FRAMES=30
    if [ "$#" -eq 2 ]; then
        case "$2" in [1-9]) export ARMR_TAPTILES_MOVE="$2";; *) usage;; esac
    fi
    mkdir -p "$ROOT/demo-output"
    export ISOMR_PRESENT_CAPTURE_INDEX=20 ISOMR_PRESENT_CAPTURE_BMP="$ROOT/demo-output/taptiles-frame20.bmp"
fi
if [ ! -f "$ROOT/examples/taptiles/build/payload/lib/arm64-v8a/libtaptiles.so" ]; then
    "$ROOT/armr-taptiles.sh" import taptiles "$ROOT/examples/taptiles/taptiles.apk"
fi
if [ "$mode" = desktop ]; then
    "$ROOT/armr-taptiles.sh" run taptiles --wait native-render-timeout=3600
else
    "$ROOT/armr-taptiles.sh" run taptiles --wait
fi
