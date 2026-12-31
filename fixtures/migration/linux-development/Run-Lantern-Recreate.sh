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
        ;;
    *) echo "Usage: $0 [--headless]" >&2; exit 2;;
esac
if [ ! -f "$ROOT/examples/lantern_recreate/build/payload/lib/arm64-v8a/liblantern_harbor.so" ]; then
    "$ROOT/armr-lantern-recreate.sh" import lantern_harbor "$ROOT/examples/lantern_harbor/lantern_harbor.apk"
fi
# Deliberately separate profile and state. One actual Activity recreation at
# the midpoint; normal Lantern Harbor retains its own profile and save data.
if [ "$mode" = desktop ]; then
    "$ROOT/armr-lantern-recreate.sh" run lantern_harbor --wait native-render-timeout=12
else
    "$ROOT/armr-lantern-recreate.sh" run lantern_harbor --wait
fi
