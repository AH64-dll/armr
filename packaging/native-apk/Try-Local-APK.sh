#!/bin/sh
# Prepare without executing. A separate explicit run trusts native guest code.
set -eu
R=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
export ARMR_BUILD_DIR="$R/bin" ARMR_AUDIO_HOST_LIBRARY="$R/bin/libarmr_audio_host.so" LD_LIBRARY_PATH="$R/lib"
usage() {
    printf '%s\n' "Prepare: $0 prepare trusted.apk NEW_DIRECTORY [worker|owner|guest_owner]" "Run: $0 run --trusted-local-app DIRECTORY [--headless]" "No uploads. Only run APKs you trust: this is not an Android security sandbox." >&2
    exit 2
}
case ${1:-} in
    prepare)
        [ "$#" -eq 3 ] || [ "$#" -eq 4 ] || usage
        if [ "$#" -eq 4 ]; then
            exec "$R/bin/armr" prepare-native --trusted-local-apk "$2" "$3" --presentation "$4"
        fi
        exec "$R/bin/armr" prepare-native --trusted-local-apk "$2" "$3"
        ;;
    run)
        [ "$#" -eq 3 ] || [ "$#" -eq 4 ] || usage
        [ "$2" = --trusted-local-app ] || usage
        ARMR_HOME=$(CDPATH= cd -- "$3" && pwd -P);export ARMR_HOME
        [ -f "$ARMR_HOME/games/app.profile" ] || { printf '%s\n' 'Prepared app.profile is missing.' >&2; exit 2; }
        case ${4:-desktop} in
           --headless)
              export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
              # Headless mode has no physical output. Desktop mode retains the normal audio configuration.
              export ARMR_AUDIO=0
              mkdir -p "$ARMR_HOME/evidence"
              E=$(mktemp -d "$ARMR_HOME/evidence/run-XXXXXXXX")
              printf 'Local offscreen evidence (only when the app presents): %s\n' "$E"
              export ARMR_WINDOW_CAPTURE_INDEX=5 ARMR_WINDOW_CAPTURE_BMP="$E/window.bmp"
              export ISOMR_PRESENT_CAPTURE_INDEX=1 ISOMR_PRESENT_CAPTURE_BMP="$E/surface.bmp"
              exec "$R/bin/armr" run app --wait native-render-timeout=5
              ;;
           desktop) exec "$R/bin/armr" run app --wait native-render-timeout=3600 ;;
           *) usage ;;
        esac
        ;;
    *) usage ;;
esac
