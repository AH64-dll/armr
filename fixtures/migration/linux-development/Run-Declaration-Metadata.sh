#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
case "${1:-}" in
  "") [ "$#" -eq 0 ] || exit 2;;
  --headless) [ "$#" -eq 1 ] || exit 2;;
  *) echo "Usage: $0 [--headless]" >&2; exit 2;;
esac
export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
. "$ROOT/headless-alsa.sh"
armr_headless_alsa "$ROOT/demo/asound-null.conf"
export ARMR_AUDIO="${ARMR_AUDIO:-1}"
export ARMR_TEST_FRAMES=240
mkdir -p "$ROOT/demo-output"
export ISOMR_PRESENT_CAPTURE_INDEX=120 ISOMR_PRESENT_CAPTURE_BMP="$ROOT/demo-output/declaration-metadata-frame120.bmp"
if [ ! -f "$ROOT/examples/declaration_metadata/build/payload/lib/arm64-v8a/libarmrtest.so" ]; then
    "$ROOT/armr-declaration-metadata.sh" import testgame "$ROOT/examples/declaration_metadata/testgame-mixed.apk"
fi
# This executes the OWNED NATIVE diagnostic driver, NOT the contained DEX.
"$ROOT/armr-declaration-metadata.sh" run testgame --wait
