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
install -m 644 -- "$repo/LICENSE" "$repo/NOTICE.md" "$bundle/"
install -Dm644 -- "$repo/LICENSES/MPL-2.0.txt" "$bundle/LICENSES/MPL-2.0.txt"
install -Dm644 -- "$repo/LICENSES/MP3-dependencies-MIT.txt" "$bundle/LICENSES/MP3-dependencies-MIT.txt"
install -Dm644 -- "$repo/LICENSES/asset-dependencies-MIT.txt" "$bundle/LICENSES/asset-dependencies-MIT.txt"
git -C "$repo" rev-parse --verify HEAD > "$bundle/BUILD-COMMIT"
(cd "$bundle" && sha256sum armr ArmrCtrEntryProbe libarmr_audio_host.so LICENSE NOTICE.md LICENSES/MPL-2.0.txt LICENSES/MP3-dependencies-MIT.txt LICENSES/asset-dependencies-MIT.txt BUILD-COMMIT > SHA256SUMS)
# A freshly created archive is published only if complete. Don't replace a
# previous run's artifact if invoked locally using its path.
tar -C "$tmp" --owner=0 --group=0 --numeric-owner -czf "$tmp/runtime.tar.gz" armr-linux-runtime
ln -T -- "$tmp/runtime.tar.gz" "$out"
