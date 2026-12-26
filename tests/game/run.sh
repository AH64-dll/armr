#!/usr/bin/env bash
# Runs the test game in the Linux game host and checks its report.
# Needs xtask/linux_core.sh and tests/game/build.sh first. Without a display
# it uses Xvfb.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

host="${ARMR_BUILD_DIR:-$PWD/../../native-runtime/linux/build}/ArmrCtrEntryProbe"
[[ -x "$host" ]] || { echo "Not built: $host" >&2; exit 1; }
rm -rf build/data
mkdir -p build/data
command=("$host" --game testgame "$@")
if [[ -z "${DISPLAY:-}" ]]; then command=(xvfb-run -a "${command[@]}"); fi

status=0
timeout 120 "${command[@]}" >build/out.log 2>build/err.log || status=$?
cat build/data/report.txt 2>/dev/null || true
if [[ $status -ne 0 ]] || ! grep -q '^DONE$' build/data/report.txt ||
   grep -q ' fail$' build/data/report.txt; then
    echo "Test game FAILED (exit $status)" >&2
    tail -n 25 build/out.log build/err.log >&2
    exit 1
fi
grep 'ISOMR_PRESENT_PROBE' build/err.log build/out.log | tail -n 1 || true
echo "Test game passed"
