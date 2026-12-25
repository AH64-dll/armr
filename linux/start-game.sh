#!/usr/bin/env bash
# Launch an ARMR-supported Android game on Linux.
#
#   linux/start-game.sh            # pick from the list
#   linux/start-game.sh pvz1       # launch one directly
#   linux/start-game.sh pvz1 --foreground [extra probe options]
#
# Linux counterpart of windows/Start-ArmrGame.ps1: reads games/<id>.profile
# and runs the profile-driven game host as `--game <id>`. Logs go to
# .runtime/game_<id>_run.log and _err.log unless --foreground is given.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
build="${ARMR_BUILD_DIR:-$repo/native-runtime/linux/build}"
games="$repo/games"

field() {  # field <profile> <key>
    sed -e 's/#.*//' "$1" | sed -n -E "s/^[[:space:]]*$2[[:space:]]*=[[:space:]]*(.*[^[:space:]])[[:space:]]*$/\1/p" | head -n1
}

game="${1:-}"
if [[ -z "$game" ]]; then
    mapfile -t profiles < <(ls "$games"/*.profile)
    echo "ARMR - supported games"
    for i in "${!profiles[@]}"; do
        p="${profiles[$i]}"
        printf '  [%d] %s  (%s, driver=%s)\n' $((i + 1)) "$(field "$p" name)" \
            "$(basename "$p" .profile)" "$(field "$p" driver)"
    done
    read -r -p "Select a game number: " pick
    [[ "$pick" =~ ^[0-9]+$ ]] && (( pick >= 1 && pick <= ${#profiles[@]} )) ||
        { echo "invalid selection '$pick'" >&2; exit 1; }
    game="$(basename "${profiles[$((pick - 1))]}" .profile)"
else
    shift
fi
profile="$games/$game.profile"
[[ -f "$profile" ]] || { echo "no manifest for game '$game' in $games" >&2; exit 1; }

foreground=0
if [[ "${1:-}" == "--foreground" ]]; then foreground=1; shift; fi

if [[ -n "$(field "$profile" exe)" ]]; then
    echo "$(field "$profile" name) uses its own host program, which is not on Linux yet." >&2
    exit 1
fi
host="$build/ArmrCtrEntryProbe"
[[ -x "$host" ]] || { echo "Not built: $host. Run xtask/linux_core.sh first." >&2; exit 1; }
payload="$(field "$profile" payload_dir)"
[[ "$payload" = /* ]] || payload="$repo/$payload"
if [[ ! -f "$payload/$(field "$profile" root_lib)" ]]; then
    echo "$(field "$profile" name) is not imported. Run: linux/import-game.py --game $game --package <your .apk/.xapk>" >&2
    exit 1
fi
timeout="$(field "$profile" render_timeout)"
args=(--game "$game" "native-render-timeout=${timeout:-600}" "$@")

echo "Launching $(field "$profile" name) ($game)"
echo "  host: $host"
echo "  args: ${args[*]}"
cd "$repo"
if [[ $foreground -eq 1 ]]; then
    exec "$host" "${args[@]}"
fi
mkdir -p "$repo/.runtime"
out="$repo/.runtime/game_${game}_run.log"
err="$repo/.runtime/game_${game}_err.log"
echo "  log : $out"
"$host" "${args[@]}" >"$out" 2>"$err" &
echo "launched PID=$! game=$game out=$out err=$err"
