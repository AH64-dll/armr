#!/bin/sh
# Offline, guest-owned Stage-A checks. This does not certify arbitrary binaries or sandbox the guest.
set -eu
if [ "$#" -ne 2 ] || [ "$(uname -sm)" != "Linux x86_64" ]; then
    echo "Usage (Linux x86-64): sh xtask/check_owned_linux.sh /path/to/pinned/libarmr_dynarmic_owned.so expected_sha256" >&2; exit 2
fi
case "$2" in ''|*[!0123456789abcdef]*) echo 'expected lowercase SHA-256' >&2; exit 2;; esac
[ "${#2}" = 64 ] || { echo 'expected 64 hex digits' >&2; exit 2; }
case "$1" in /*) source_lib=$1;; *) source_lib="$PWD/$1";; esac
[ -f "$source_lib" ] || { echo 'expected the already built trusted native wrapper' >&2; exit 2; }
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
mkdir "$temp/lib"; cp -- "$source_lib" "$temp/lib/libarmr_dynarmic_owned.so"
actual=$(sha256sum "$temp/lib/libarmr_dynarmic_owned.so"); actual=${actual%% *}
[ "$actual" = "$2" ] || { echo 'refusing a changed/wrong wrapper' >&2; exit 1; }
if [ -n "${LD_PRELOAD:-}" ]; then echo 'unset LD_PRELOAD for this check' >&2; exit 2; fi
# Use the copied bytes for every invocation, even if a parallel native build replaces source_lib.
export ARMR_JIT_LIB="$temp/lib" CARGO_TARGET_DIR="$temp/rust" CARGO_NET_OFFLINE=true
export RUSTUP_TOOLCHAIN=1.85.1 RUSTFLAGS="-Lnative=$ARMR_JIT_LIB"
export LD_LIBRARY_PATH="$ARMR_JIT_LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" MESA_SHADER_CACHE_DISABLE=true
printf 'wrapper_sha256=%s\n' "$actual"
cargo test --locked --offline --workspace --all-targets --all-features
cargo build --release --locked --offline -p armr-cli --features native-fixture
python3 tests/migration/cli_contract.py --exe "$CARGO_TARGET_DIR/release/armr"
python3 tests/migration/guest_cpu_contract.py --engine-cli --exe "$CARGO_TARGET_DIR/release/armr"
cargo run --release --locked --offline --manifest-path crates/armr-jni/fixtures/jit-table/Cargo.toml
native/angle-ffi/fixtures/run-guest-linux.sh
printf '%s\n' 'Owned source fixtures passed; not an APK launch, Windows, physical hardware, production FPS or Stage A completion.'
