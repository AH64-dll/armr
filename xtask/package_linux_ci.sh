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
elfs=(armr ArmrCtrEntryProbe libarmr_audio_host.so)
for name in "${elfs[@]}"; do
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
    elfs+=(owned_mixed_run owned_mixed_activity libarmr_dynarmic_owned.so)
fi
install -m 644 -- "$repo/LICENSE" "$repo/NOTICE.md" "$repo/packaging/linux/START-HERE" "$bundle/"
install -m 644 -- "$repo/Cargo.lock" "$bundle/"
# Audit what the delivered ELFs need from the host. Keep glibc, the dynamic
# loader, GPU drivers and the audio/viewer stack as distro packages; only
# ARMR's own outputs (and their $ORIGIN siblings) belong in this archive.
ldd_log=$tmp/runtime-ldd.txt
: > "$ldd_log"
for name in "${elfs[@]}"; do
    printf '== %s ==\n' "$name" >> "$ldd_log"
    env -u LD_LIBRARY_PATH ldd "$bundle/$name" >> "$ldd_log"
done
cat "$ldd_log"
if grep -F 'not found' "$ldd_log"; then
    echo "Unresolved runtime dependency; install the documented distro package" >&2
    exit 1
fi
# Dependencies resolved inside the staged bundle via $ORIGIN are expected.
# Any remaining path in the checkout or build tree is a packaging leak.
external_ldd=$tmp/runtime-ldd-external.txt
grep -vF -- "$bundle/" "$ldd_log" > "$external_ldd" || true
repo_real=$(cd "$repo" && pwd -P)
build_real=$(cd "$build" && pwd -P)
if grep -F -e "$repo/" -e "$repo_real/" -e "$build_real/" "$external_ldd" >/dev/null; then
    echo "Runtime dependency escapes the package into the build tree" >&2
    exit 1
fi
# This host-only SONAME is deliberately not copied; keep it documented.
if grep -F 'libluajit-5.1.so.2' "$ldd_log" >/dev/null &&
   ! grep -F 'libluajit-5.1.so.2' "$repo/packaging/linux/START-HERE" >/dev/null; then
    echo "START-HERE must document libluajit-5.1.so.2" >&2
    exit 1
fi
python3 "$repo/xtask/ci_runtime_notices.py" "$bundle" "$repo/.armr-work/dynarmic-9d4582339990d4eae53f1dc7160686920fc2075c"
git -C "$repo" rev-parse --verify HEAD > "$bundle/BUILD-COMMIT"
(cd "$bundle" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
# A freshly created archive is published only if complete. Don't replace a
# previous run's artifact if invoked locally using its path.
tar -C "$tmp" --owner=0 --group=0 --numeric-owner -czf "$tmp/runtime.tar.gz" armr-linux-runtime
ln -T -- "$tmp/runtime.tar.gz" "$out"
