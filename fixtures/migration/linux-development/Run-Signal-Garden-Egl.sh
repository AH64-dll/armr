#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
id=signal_garden_egl
payload=payload
mode=desktop
capture=18
case "${1:-}" in
  "") [ "$#" -eq 0 ] || exit 2;;
  --headless) [ "$#" -eq 1 ] || exit 2; mode=headless;;
  --recreate) [ "$#" -eq 1 ] || exit 2; mode=headless; id=signal_garden_egl_recreate; payload=recreate-payload; capture=120;;
  *) echo "Usage: $0 [--headless|--recreate]" >&2;exit 2;;
esac
if [ "$mode" = headless ]; then
  export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
  . "$ROOT/headless-alsa.sh"
  armr_headless_alsa "$ROOT/demo/asound-null.conf"
  mkdir -p "$ROOT/demo-output"
  export ISOMR_PRESENT_CAPTURE_INDEX="$capture" ISOMR_PRESENT_CAPTURE_BMP="$ROOT/demo-output/$id-frame$capture.bmp"
fi
if [ ! -f "$ROOT/examples/signal_garden_egl/build/$payload/lib/arm64-v8a/libsignal_garden.so" ];then
  "$ROOT/armr-signal-garden-egl.sh" import "$id" "$ROOT/examples/signal_garden_egl/signal_garden_egl.apk"
fi
if [ "$mode" = desktop ];then
  "$ROOT/armr-signal-garden-egl.sh" run "$id" --wait native-render-timeout=3600
else
  "$ROOT/armr-signal-garden-egl.sh" run "$id" --wait
fi
