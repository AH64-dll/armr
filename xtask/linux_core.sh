#!/usr/bin/env bash
# Builds the Linux runtime core and runs its host tests.
#
#   xtask/linux_core.sh [--provision] [build-directory]
#
# --provision installs the build packages with apt (Debian/Ubuntu) first.
# Dynarmic is fetched at the pinned commit, the runtime's one Dynarmic patch
# is applied, and the result is cached under .armr-work/ next to the repo.
# Needs no game files and no network once the cache is warm.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
provision=0
if [[ "${1:-}" == "--provision" ]]; then
    provision=1
    shift
fi
defer_host_tests=0
if [[ "${1:-}" == "--defer-host-tests" ]]; then
    defer_host_tests=1
    shift
fi
build_dir="${1:-$repo_root/native-runtime/linux/build}"
work_dir="$repo_root/.armr-work"
dynarmic_url="https://github.com/azahar-emu/dynarmic.git"
dynarmic_pin="9d4582339990d4eae53f1dc7160686920fc2075c"
dynarmic_dir="$work_dir/dynarmic-$dynarmic_pin"
patch="$repo_root/native-runtime/win/third_party/patches/dynarmic-a64-hook-hint-instructions.patch"

if [[ $provision -eq 1 ]]; then
    sudo apt-get update
    sudo apt-get install -y --no-install-recommends \
        build-essential cmake ninja-build pkg-config git \
        libluajit-5.1-dev libvorbis-dev rapidjson-dev libboost-dev \
        default-jdk-headless libsdl2-dev libegl-dev libgles-dev \
        libegl-mesa0 libgl1-mesa-dri xvfb xauth libasound2-dev
fi

# Part of the runtime is Rust (crates/armr-runtime).
if ! command -v cargo >/dev/null 2>&1; then
    echo "Rust (cargo) is required; install it from https://rustup.rs" >&2
    exit 1
fi

# Complete rust-toolchain.toml's toolchain and component installation once,
# before CMake/Ninja can start multiple cargo builds that would each trigger
# rustup's lazy installer concurrently. A standalone exact cargo without
# rustup is intentionally accepted.
if command -v rustup >/dev/null 2>&1; then
    (
        cd "$repo_root"
        rustup show active-toolchain
        rustup component add rustfmt clippy
        cargo --version
        rustfmt --version
        cargo clippy --version
    )
fi

if [[ ! -f "$dynarmic_dir/CMakeLists.txt" ]]; then
    mkdir -p "$work_dir"
    rm -rf "$dynarmic_dir.tmp"
    git init -q "$dynarmic_dir.tmp"
    git -C "$dynarmic_dir.tmp" remote add origin "$dynarmic_url"
    git -C "$dynarmic_dir.tmp" fetch -q --depth 1 origin "$dynarmic_pin"
    git -C "$dynarmic_dir.tmp" checkout -q FETCH_HEAD
    git -C "$dynarmic_dir.tmp" submodule update -q --init --recursive --depth 1
    mv "$dynarmic_dir.tmp" "$dynarmic_dir"
fi
revision="$(git -C "$dynarmic_dir" rev-parse HEAD)"
if [[ "$revision" != "$dynarmic_pin" ]]; then
    echo "Dynarmic must be at $dynarmic_pin (found $revision)" >&2
    exit 1
fi
# Same rule as windows/Build-ArmrAarch64.ps1: apply the patch to a clean
# checkout, accept a checkout that carries exactly that patch, refuse others.
if [[ -n "$(git -C "$dynarmic_dir" ls-files --others --exclude-standard)" ]]; then
    echo "Dynarmic checkout has untracked files; delete $dynarmic_dir" >&2
    exit 1
fi
if git -C "$dynarmic_dir" diff --quiet HEAD; then
    git -C "$dynarmic_dir" apply "$patch"
    echo "Applied Dynarmic patch: $(basename "$patch")"
elif ! git -C "$dynarmic_dir" apply --reverse --check "$patch" 2>/dev/null; then
    echo "Dynarmic checkout has changes other than $(basename "$patch"); delete $dynarmic_dir" >&2
    exit 1
fi

owned_ffi_cmake=-DISOMR_BUILD_OWNED_DYNARMIC_FFI=OFF
if [[ "${ISOMR_BUILD_OWNED_DYNARMIC_FFI:-0}" == "1" ]]; then
    owned_ffi_cmake=-DISOMR_BUILD_OWNED_DYNARMIC_FFI=ON
fi

cmake -S "$repo_root/native-runtime/win/aarch64" -B "$build_dir" -G Ninja \
    -DCMAKE_BUILD_TYPE=RelWithDebInfo \
    -DISOMR_DYNARMIC_SOURCE="$dynarmic_dir" \
    "$owned_ffi_cmake"
cmake --build "$build_dir"


# The sound library (crates/armr-audio-host) sits next to the game host,
# where host_audio.cpp looks for it.
(cd "$repo_root" && cargo build --locked --release -p armr-audio-host \
    --target-dir "$build_dir/rust")
cp "$build_dir/rust/release/libarmr_audio_host.so" "$build_dir/"
echo "Sound library: $build_dir/libarmr_audio_host.so"

# The command that imports, runs and stops games.
(cd "$repo_root" && cargo build --locked --release -p armr-cli --features import-apk \
    --target-dir "$build_dir/rust")
cp "$build_dir/rust/release/armr" "$build_dir/"
echo "Command: $build_dir/armr"


# Host tests load the audio helper at runtime. Running before it was copied
# accidentally tested the helper-missing variant instead of this build.
if [[ "$defer_host_tests" == 0 ]]; then
    ctest --test-dir "$build_dir" --output-on-failure
fi
