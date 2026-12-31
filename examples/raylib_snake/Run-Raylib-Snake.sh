#!/bin/sh
# Installed launcher for the original raylib Android Snake game.
set -eu
R=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
case "$#:${1:-}" in
  0:) mode=desktop ;;
  1:--headless) mode=headless ;;
  *) printf '%s\n' 'Usage: ./Run-Raylib-Snake.sh [--headless]' >&2;exit 2 ;;
esac
export ARMR_HOME="$R/examples/raylib_snake" ARMR_BUILD_DIR="$R/bin"
export LD_LIBRARY_PATH="$R/lib" ARMR_AUDIO=0
if [ "$mode" = headless ]; then
    export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
    mkdir -p "$R/demo-output"
    export ARMR_WINDOW_CAPTURE_INDEX="${ARMR_SNAKE_CAPTURE_INDEX:-5}"
    export ARMR_WINDOW_CAPTURE_BMP="$R/demo-output/raylib-snake.bmp"
fi
if [ ! -f "$ARMR_HOME/payload/lib/arm64-v8a/libraysnake.so" ]; then
    "$R/bin/armr" import raysnake "$ARMR_HOME/raysnake.apk"
fi
if [ "$mode" = desktop ]; then
    "$R/bin/armr" run raysnake --wait native-render-timeout=3600
else
    "$R/bin/armr" run raysnake --wait
fi
