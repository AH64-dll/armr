#!/bin/sh
# Installed package launcher for the same app with two real Android manifests.
set -eu
R=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
usage(){ printf '%s\n' 'Usage: ./Run-Declared-Orientation.sh portrait|landscape [--headless]' >&2; exit 2; }
case "${1:-}" in portrait|landscape) shape=$1;; *) usage;; esac
if [ "$#" -eq 1 ]; then mode=desktop
elif [ "$#" -eq 2 ] && [ "$2" = --headless ]; then mode=headless
else usage; fi
export ARMR_HOME="$R/examples/declared-orientation/$shape" ARMR_BUILD_DIR="$R/bin" LD_LIBRARY_PATH="$R/lib" ARMR_AUDIO=0
if [ "$mode" = headless ]; then
    export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
    mkdir -p "$R/demo-output"
    export ISOMR_PRESENT_CAPTURE_INDEX=18 ISOMR_PRESENT_CAPTURE_BMP="$R/demo-output/declared-$shape.bmp"
fi
if [ ! -f "$ARMR_HOME/build/payload/lib/arm64-v8a/libsignal_garden.so" ]; then
    "$R/bin/armr" import signal_garden "$ARMR_HOME/signal_garden-$shape.apk"
fi
if [ "$mode" = desktop ]; then
    "$R/bin/armr" run signal_garden --wait native-render-timeout=3600
else
    "$R/bin/armr" run signal_garden --wait
fi
"$R/bin/armr" list
