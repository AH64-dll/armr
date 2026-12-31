#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
mode=desktop
case "${1:-}" in
    "") [ "$#" -eq 0 ] || exit 2;;
    --headless)
        [ "$#" -eq 1 ] || exit 2
        mode=headless
        export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
        . "$ROOT/headless-alsa.sh"
        armr_headless_alsa "$ROOT/demo/asound-null.conf"
        mkdir -p "$ROOT/demo-output"
        export ISOMR_PRESENT_CAPTURE_INDEX=18 ISOMR_PRESENT_CAPTURE_BMP="$ROOT/demo-output/signal-garden-frame18.bmp"
        ;;
    *) echo "Usage: $0 [--headless]" >&2; exit 2;;
esac
if [ ! -f "$ROOT/examples/signal_garden/build/payload/lib/arm64-v8a/libsignal_garden.so" ]; then
    "$ROOT/armr-signal-garden.sh" import signal_garden "$ROOT/examples/signal_garden/signal_garden.apk"
fi
# Desktop receives actual host input; headless runs the finite two-second
# profile and does not inject any pointer or keyboard events.
if [ "$mode" = desktop ]; then
    "$ROOT/armr-signal-garden.sh" run signal_garden --wait native-render-timeout=3600
else
    "$ROOT/armr-signal-garden.sh" run signal_garden --wait
fi
