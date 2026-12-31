#!/usr/bin/env bash
# Pack the tested Linux x86-64 host outputs, not the checkout, game data or
# toolchain. A tar inside the CI download retains executable permissions.
set -euo pipefail
[[ $# == 2 ]] || { echo "usage: package_linux_ci.sh BUILD_DIR OUTPUT.tar.gz" >&2; exit 2; }
build=$1
out=$2
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
tmp=$(mktemp -d -- "$(dirname -- "$out")/.armr-linux-package.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
bundle=$tmp/armr-linux-runtime
mkdir "$bundle"
for name in armr ArmrCtrEntryProbe libarmr_audio_host.so; do
    f=$build/$name
    [[ -f "$f" && ! -L "$f" && -s "$f" ]] || { echo "Missing runtime output: $f" >&2; exit 1; }
    case $name in
        *.so) mode=644 ;;
        *) [[ -x "$f" ]] || { echo "Not executable: $f" >&2; exit 1; }; mode=755 ;;
    esac
    install -m "$mode" -- "$f" "$bundle/$name"
done
mixed=$build/rust/release/examples/owned_mixed_activity
dynarmic=$build/libarmr_dynarmic_owned.so
if [[ -e "$mixed" || -L "$mixed" || -e "$dynarmic" || -L "$dynarmic" ]]; then
    [[ -f "$mixed" && ! -L "$mixed" && -x "$mixed" ]] || { echo "Missing or invalid optional diagnostic: $mixed" >&2; exit 1; }
    [[ -f "$dynarmic" && ! -L "$dynarmic" && -s "$dynarmic" ]] || { echo "Missing optional diagnostic library: $dynarmic" >&2; exit 1; }
    generic=$build/rust/release/examples/owned_mixed_run
    [[ -f "$generic" && ! -L "$generic" && -x "$generic" ]] || { echo "Missing or invalid optional mixed-Activity runner" >&2; exit 1; }
    install -m 755 -- "$generic" "$bundle/owned_mixed_run"
    install -m 755 -- "$mixed" "$bundle/owned_mixed_activity"
    install -m 644 -- "$dynarmic" "$bundle/libarmr_dynarmic_owned.so"
fi
install -m 644 -- "$repo/LICENSE" "$repo/NOTICE.md" "$bundle/"
install -m 644 -- "$repo/Cargo.lock" "$bundle/"
python3 "$repo/xtask/ci_runtime_notices.py" "$bundle" "$repo/.armr-work/dynarmic-9d4582339990d4eae53f1dc7160686920fc2075c"
git -C "$repo" rev-parse --verify HEAD > "$bundle/BUILD-COMMIT"
(cd "$bundle" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
# A freshly created archive is published only if complete. Don't replace a
# previous run's artifact if invoked locally using its path.
tar -C "$tmp" --owner=0 --group=0 --numeric-owner -czf "$tmp/runtime.tar.gz" armr-linux-runtime
ln -T -- "$tmp/runtime.tar.gz" "$out"
