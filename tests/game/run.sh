#!/usr/bin/env bash
# Imports the test game with the armr command, runs it in the Linux game host
# and checks its report. Then starts it again and stops it with armr.
# Needs xtask/linux_core.sh and tests/game/build.sh first. Without a display
# it uses Xvfb.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

export ARMR_HOME="$PWD"
export ARMR_BUILD_DIR="${ARMR_BUILD_DIR:-$(cd ../.. && pwd)/native-runtime/linux/build}"
armr="$ARMR_BUILD_DIR/armr"
for program in "$armr" "$ARMR_BUILD_DIR/ArmrCtrEntryProbe"; do
    [[ -x "$program" ]] || { echo "Not built: $program" >&2; exit 1; }
done
if [[ -z "${DISPLAY:-}" ]]; then
    # Not exec: as process 1 of a container xvfb-run would wait forever.
    xvfb-run -a "$PWD/run.sh" "$@"
    exit
fi

"$armr" remove testgame --saves
"$armr" import testgame build/testgame.apk
status=0
timeout 120 "$armr" run testgame --wait "$@" >build/out.log 2>build/err.log || status=$?
report=build/data/report.txt
cat "$report" 2>/dev/null || true
if [[ $status -ne 0 ]] || ! grep -q '^DONE$' "$report" ||
   grep -q ' fail$' "$report"; then
    echo "Test game FAILED (exit $status)" >&2
    tail -n 25 build/out.log build/err.log >&2
    exit 1
fi

ARMR_TEST_FRAMES=1000000 "$armr" run testgame
sleep 2
"$armr" list | tee build/list.txt
grep -q 'running' build/list.txt
"$armr" stop testgame
"$armr" list | grep -q 'ready'
echo "Test game passed"
