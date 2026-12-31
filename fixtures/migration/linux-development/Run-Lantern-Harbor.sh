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
        export ISOMR_PRESENT_CAPTURE_INDEX=18 ISOMR_PRESENT_CAPTURE_BMP="$ROOT/demo-output/lantern-harbor-frame18.bmp"
        ;;
    *) echo "Usage: $0 [--headless]" >&2; exit 2;;
esac
if [ ! -f "$ROOT/examples/lantern_harbor/build/payload/lib/arm64-v8a/liblantern_harbor.so" ]; then
    "$ROOT/armr-lantern-harbor.sh" import lantern_harbor "$ROOT/examples/lantern_harbor/lantern_harbor.apk"
fi
# Worker owns rendering. Ordinary headless mode does not synthesize input.
if [ "$mode" = desktop ]; then
    "$ROOT/armr-lantern-harbor.sh" run lantern_harbor --wait native-render-timeout=3600
else
    "$ROOT/armr-lantern-harbor.sh" run lantern_harbor --wait
fi
