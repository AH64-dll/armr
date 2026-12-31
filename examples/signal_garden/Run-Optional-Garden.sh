#!/bin/sh
# Installed next to armr.sh in the development archive; uses its own app library.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
export ARMR_HOME="$ROOT/examples/optional_garden" ARMR_BUILD_DIR="$ROOT/bin"
export ARMR_AUDIO_HOST_LIBRARY="$ROOT/bin/libarmr_audio_host.so" LD_LIBRARY_PATH="$ROOT/lib"
case "${1:-}" in
    --headless)
        [ "$#" -eq 1 ] || exit 2
        export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
        . "$ROOT/headless-alsa.sh"; armr_headless_alsa "$ROOT/demo/asound-null.conf"
        mkdir -p "$ROOT/demo-output"
        export ISOMR_PRESENT_CAPTURE_INDEX=18 ISOMR_PRESENT_CAPTURE_BMP="$ROOT/demo-output/optional-garden-frame18.bmp";;
    "") [ "$#" -eq 0 ] || exit 2;;
    *) echo 'Usage: ./Run-Optional-Garden.sh [--headless]' >&2; exit 2;;
esac
if [ ! -f "$ARMR_HOME/build/payload/lib/arm64-v8a/libsignal_garden.so" ]; then
    "$ROOT/bin/armr" import signal_garden "$ARMR_HOME/signal_garden_optional.apk"
fi
if [ "${1:-}" = --headless ]; then "$ROOT/bin/armr" run signal_garden --wait
else "$ROOT/bin/armr" run signal_garden --wait native-render-timeout=3600; fi
