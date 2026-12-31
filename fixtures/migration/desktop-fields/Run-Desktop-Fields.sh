#!/bin/sh
# Separate opt-in desktop JVM interoperability demonstration, not Android ART.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
JDK=${1:-${JAVA_HOME:-}}
case "$JDK" in
  /*) ;;
  *) echo "Usage: $0 /absolute/path/to/trusted-linux-openjdk-21 (or set JAVA_HOME)" >&2; exit 2;;
esac
JVM="$JDK/lib/server/libjvm.so"
JSIG="$JDK/lib/libjsig.so"
if [ ! -r "$JVM" ] || [ ! -r "$JSIG" ]; then
  echo "A genuine matching desktop OpenJDK with libjvm.so and libjsig.so is required. No JDK is bundled." >&2
  exit 2
fi
export LC_ALL=C.UTF-8
export LD_LIBRARY_PATH="$ROOT/lib" LD_PRELOAD="$JSIG" JAVA_TOOL_OPTIONS=-Xcheck:jni
export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
export ARMR_AUDIO_HOST_LIBRARY="$ROOT/bin/libarmr_audio_host.so"
# Some desktop JDKs fail URLClassPath decoding for a supplementary
# Unicode character in an absolute classpath. Use one private temporary
# ASCII class directory for this specific owned class; the guest ELF
# remains in the original package directory. Never copy user classes.
WORK=$(mktemp -d /tmp/armr-desktop-fields.XXXXXXXX)
trap 'rm -rf -- "$WORK"' 0
cp "$ROOT/demo/asound-null.conf" "$WORK/asound.conf"
export ALSA_CONFIG_PATH="$WORK/asound.conf"
mkdir "$WORK/isomr"
cp "$ROOT/examples/desktop_fields/classes/isomr/Probe.class" "$WORK/isomr/"
"$ROOT/bin/ArmrGuestJniDesktopSmoke" "$JVM" "$WORK" "$ROOT/examples/desktop_fields/libarmrdesktopfields.so"
