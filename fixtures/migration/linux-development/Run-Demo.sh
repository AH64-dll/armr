#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
case "${1:-}" in
  "") ;;
  --headless)
    export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
    . "$ROOT/headless-alsa.sh"
    armr_headless_alsa "$ROOT/demo/asound-null.conf"
    export ARMR_AUDIO="${ARMR_AUDIO:-1}"
    mkdir -p "$ROOT/demo-output"
    export ISOMR_PRESENT_CAPTURE_INDEX=120 ISOMR_PRESENT_CAPTURE_BMP="$ROOT/demo-output/frame120.bmp"
    ;;
  *) echo "Usage: $0 [--headless]" >&2; exit 2;;
esac
export ARMR_TEST_FRAMES="${ARMR_TEST_FRAMES:-240}"
if [ ! -f "$ROOT/tests/game/build/payload/lib/arm64-v8a/libarmrtest.so" ]; then
  "$ROOT/armr.sh" import testgame "$ROOT/demo/testgame.apk"
fi
"$ROOT/armr.sh" run testgame --wait
