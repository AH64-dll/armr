#!/bin/sh
# Installed launcher for the first-party RGB565 Pulse Tiles activity.
set -eu
R=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
case "$#:${1:-}" in
  0:) mode=desktop ;;
  1:--headless) mode=headless ;;
  *) printf '%s\n' 'Usage: ./Run-Pulse-Tiles.sh [--headless]' >&2;exit 2 ;;
esac
export ARMR_HOME="$R/examples/pulse_tiles" ARMR_BUILD_DIR="$R/bin"
export LD_LIBRARY_PATH="$R/lib" ARMR_AUDIO=0
if [ "$mode" = headless ]; then
    export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
    mkdir -p "$R/demo-output"
    export ISOMR_PRESENT_CAPTURE_INDEX="${ARMR_PULSE_CAPTURE_INDEX:-1}"
    export ISOMR_PRESENT_CAPTURE_BMP="$R/demo-output/pulse-tiles.bmp"
fi
if [ ! -f "$ARMR_HOME/payload/lib/arm64-v8a/libnative-activity.so" ]; then
    "$R/bin/armr" import pulse-tiles "$ARMR_HOME/native-activity.apk"
fi
if [ "$mode" = desktop ]; then
    "$R/bin/armr" run pulse-tiles --wait native-render-timeout=3600
else
    "$R/bin/armr" run pulse-tiles --wait
fi
