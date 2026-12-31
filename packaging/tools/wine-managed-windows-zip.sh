#!/bin/sh
# Optional manual rehearsal of the exact staged Windows x64 ZIP through Wine.
# Never installs Wine, downloads data, reuses a personal prefix or extracts
# arbitrary archive members; use the shipped strict package verifier first.
set -eu
umask 077

usage() {
    printf '%s\n' \
        "Usage: $0 STAGED_WINDOWS_ZIP [EXPECTED_SHA256]" \
        "Runs the verified staged armr.exe in a new Wine prefix and disposable library." >&2
    exit 2
}

fail_blocked() {
    reason=$1
    logfile=${2:-}
    printf 'ARMR_WINE_RESULT=blocked reason=%s\n' "$reason" >&2
    if [ -n "$logfile" ] && [ -s "$logfile" ]; then
        printf '%s\n' '--- child output (stdout+stderr) ---' >&2
        cat -- "$logfile" >&2
        printf '%s\n' '--- end child output ---' >&2
    fi
    exit 1
}

[ "$#" -ge 1 ] && [ "$#" -le 2 ] || usage
ZIP=$1
EXPECTED=${2:-}
[ -f "$ZIP" ] && [ ! -L "$ZIP" ] || fail_blocked missing-or-symlink-zip
case "$ZIP" in
    /*) ;;
    *) ZIP=$(CDPATH= cd -- "$(dirname -- "$ZIP")" && pwd -P)/$(basename -- "$ZIP") ;;
esac
command -v python3 >/dev/null 2>&1 || fail_blocked python3-not-found
ZIP_SHA=$(python3 - "$ZIP" <<'PY'
import hashlib
import sys
h = hashlib.sha256()
with open(sys.argv[1], "rb") as f:
    for chunk in iter(lambda: f.read(1 << 20), b""):
        h.update(chunk)
print(h.hexdigest())
PY
) || fail_blocked compute-zip-sha256
printf 'outer_zip_sha256=%s\n' "$ZIP_SHA"
if [ -n "$EXPECTED" ]; then
    EXPECTED=$(printf '%s' "$EXPECTED" | tr 'A-F' 'a-f')
    case "$EXPECTED" in
        ''|*[!0-9a-f]*) fail_blocked invalid-expected-sha256 ;;
    esac
    [ "${#EXPECTED}" -eq 64 ] || fail_blocked invalid-expected-sha256
    printf 'expected_zip_sha256=%s\n' "$EXPECTED"
    [ "$EXPECTED" = "$ZIP_SHA" ] || fail_blocked zip-sha256-mismatch
fi

[ "$(uname -s)" = Linux ] || {
    printf 'ARMR_WINE_RESULT=unsupported reason=requires-linux-wine\n'
    exit 77
}
command -v timeout >/dev/null 2>&1 || fail_blocked timeout-utility-not-found
WINE_BIN=${WINE:-}
if [ -z "$WINE_BIN" ]; then
    if command -v wine >/dev/null 2>&1; then
        WINE_BIN=wine
    elif command -v wine64 >/dev/null 2>&1; then
        WINE_BIN=wine64
    fi
fi
if [ -z "$WINE_BIN" ] || ! command -v "$WINE_BIN" >/dev/null 2>&1; then
    printf 'ARMR_WINE_RESULT=unsupported reason=wine-not-found\n'
    exit 77
fi

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd -P)
BUILDER="$ROOT/fixtures/migration/dex-activity/build_fixture.py"
PACKAGER="$ROOT/xtask/package_windows_ci.py"
[ -f "$BUILDER" ] || fail_blocked missing-fixture-builder
[ -f "$PACKAGER" ] || fail_blocked missing-package-verifier

WORK_RAW=$(mktemp -d "${TMPDIR:-/tmp}/armr-wine-rehearsal-XXXXXX") ||
    fail_blocked create-tempdir
WORK=$(CDPATH= cd -- "$WORK_RAW" && pwd -P)
cleanup() {
    if [ "${ARMR_WINE_KEEP:-0}" = 1 ]; then
        printf 'evidence_dir=%s\n' "$WORK" >&2
    else
        rm -rf -- "$WORK" || true
    fi
}
trap cleanup EXIT
trap 'exit 130' HUP INT TERM

win_path() {
    # A fresh Wine prefix maps drive Z: to the POSIX root.
    python3 -c 'from pathlib import PureWindowsPath; import sys; print(str(PureWindowsPath("Z:/") / sys.argv[1].lstrip("/")))' "$1"
}

EXTRACT="$WORK/extracted"
if ! python3 "$PACKAGER" verify "$ZIP" "$EXTRACT" \
        >"$WORK/package-verify.log" 2>&1; then
    fail_blocked package-verification "$WORK/package-verify.log"
fi
BUNDLE="$EXTRACT/armr-windows-runtime"
EXE="$BUNDLE/armr.exe"
AUDIO="$BUNDLE/armr_audio_host.dll"
[ -f "$EXE" ] || fail_blocked package-missing-armr-exe
[ -f "$AUDIO" ] || fail_blocked package-missing-audio-host
[ -f "$BUNDLE/BUILD-COMMIT" ] || fail_blocked package-missing-commit
printf 'commit=%s\n' "$(tr -d '\r\n' < "$BUNDLE/BUILD-COMMIT")"

if ! python3 "$BUILDER" --out "$WORK/fixture" \
        >"$WORK/fixture.log" 2>&1; then
    fail_blocked fixture-generation "$WORK/fixture.log"
fi
APK="$WORK/fixture/owned-dex.apk"
[ -f "$APK" ] || fail_blocked fixture-missing-owned-dex-apk

PREFIX="$WORK/prefix"
LIBRARY="$WORK/library"
[ ! -e "$PREFIX" ] || fail_blocked prefix-not-new
WIN_BUNDLE=$(win_path "$BUNDLE")
WIN_LIBRARY=$(win_path "$LIBRARY")
WIN_APK=$(win_path "$APK")
WIN_AUDIO=$(win_path "$AUDIO")

if ! env WINEPREFIX="$PREFIX" WINEARCH=win64 "$WINE_BIN" --version \
        >"$WORK/wine-version.out" 2>"$WORK/wine-version.err"; then
    cat -- "$WORK/wine-version.out" "$WORK/wine-version.err" >&2
    fail_blocked wine-version
fi
WINE_VERSION=$(tr -d '\r' < "$WORK/wine-version.out" | sed -n '1p')
[ -n "$WINE_VERSION" ] || fail_blocked empty-wine-version
if [ -s "$WORK/wine-version.err" ]; then
    cat -- "$WORK/wine-version.err" >&2
fi
printf 'wine_version=%s\n' "$WINE_VERSION"
printf 'wine_prefix_arch=win64\n'
printf 'display=%s wayland=%s\n' "${DISPLAY:-unset}" "${WAYLAND_DISPLAY:-unset}"
printf 'scope=managed-fixture-only graphics=not-exercised audio=not-exercised native-windows=not-tested\n'

run_wine() {
    step=$1
    logfile=$2
    shift 2
    set +e
    timeout -k 5s 100s env -u OPENCODE_API_KEY -u GH_TOKEN -u GITHUB_TOKEN \
        WINEPREFIX="$PREFIX" WINEARCH=win64 WINEDLLOVERRIDES="mscoree,mshtml=" "$@" >"$logfile" 2>&1
    rc=$?
    set -e
    [ "$rc" -eq 0 ] || fail_blocked "step-${step}-child-exit-${rc}" "$logfile"
}

run_wine prepare "$WORK/prepare.log" \
    ARMR_BUILD_DIR="$WIN_BUNDLE" \
    ARMR_AUDIO_HOST_LIBRARY="$WIN_AUDIO" \
    "$WINE_BIN" "$EXE" prepare-managed \
    --trusted-owned-apk "$WIN_APK" "$WIN_LIBRARY"

run_wine run "$WORK/run.log" \
    ARMR_BUILD_DIR="$WIN_BUNDLE" \
    ARMR_AUDIO_HOST_LIBRARY="$WIN_AUDIO" \
    ARMR_HOME="$WIN_LIBRARY" \
    "$WINE_BIN" "$EXE" run app --wait --trusted-owned-apk

if ! python3 - "$WORK/run.log" "$ROOT/tests/migration" >"$WORK/assertions.log" 2>&1 <<'PYTHON'
import sys
from pathlib import Path
sys.dont_write_bytecode = True
sys.path.insert(0, sys.argv[2])
from managed_range_app import observed_signals, EXPECTED
actual = observed_signals(Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace"))
if actual != EXPECTED:
    raise SystemExit(f"missing actual guest marker or finish: {sorted(actual)}")
print("guest_signals=" + ",".join(sorted(actual)))
PYTHON
then
    cat -- "$WORK/assertions.log" >&2
    fail_blocked guest-marker-or-finish "$WORK/run.log"
fi
cat -- "$WORK/assertions.log"
printf 'ARMR_WINE_RESULT=success\n'
