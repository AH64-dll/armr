#!/bin/sh
# Installed launcher for the original raylib Android Waving Cubes 3D example.
set -eu
R=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
case "$#:${1:-}" in
  0:) mode=desktop ;;
  1:--headless) mode=headless ;;
  *) printf '%s\n' 'Usage: ./Run-Waving-Cubes.sh [--headless]' >&2;exit 2 ;;
esac
export ARMR_HOME="$R/examples/waving_cubes" ARMR_BUILD_DIR="$R/bin"
export LD_LIBRARY_PATH="$R/lib" ARMR_AUDIO=0
if [ "$mode" = headless ]; then
    export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
    mkdir -p "$R/demo-output"
    export ARMR_WINDOW_CAPTURE_INDEX="${ARMR_CUBES_CAPTURE_INDEX:-5}"
    export ARMR_WINDOW_CAPTURE_BMP="$R/demo-output/waving-cubes.bmp"
fi
if [ ! -f "$ARMR_HOME/payload/lib/arm64-v8a/libwavingcubes.so" ]; then
    "$R/bin/armr" import wavingcubes "$ARMR_HOME/wavingcubes.apk"
fi
if [ "$mode" = desktop ]; then
    "$R/bin/armr" run wavingcubes --wait native-render-timeout=3600
else
    "$R/bin/armr" run wavingcubes --wait
fi
