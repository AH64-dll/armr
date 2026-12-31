#!/usr/bin/env bash
# Linux -> Windows x64 development host. Supply local, legitimate pinned SDKs.
# No networking, installers, account access, guest downloads, or remote CI.
set -euo pipefail
: "${ARMR_CROSS_TOOLCHAIN:?CMake MinGW x64 toolchain file}"
: "${ARMR_DYNARMIC_SOURCE:?pinned Dynarmic source with the ARMR hint patch}"
: "${ARMR_WINDOWS_INCLUDE:?SDK include root containing EGL/eglext_angle.h, GLES2, RapidJSON and Vorbis}"
: "${ARMR_WINDOWS_DLL_DIR:?directory with your genuine Windows ANGLE, LuaJIT and Vorbis DLLs}"
: "${ARMR_WINDOWS_LUA_INCLUDE:?directory containing the matching lua.h}"
repo=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
build=${ARMR_CROSS_BUILD_DIR:-"$repo/build-windows-cross"}
target=${CARGO_TARGET_DIR:-"$build/cargo-target"}
mkdir -p -- "$build" "$target"
target=$(cd -- "$target" && pwd -P)
export CARGO_TARGET_DIR="$target"
cd -- "$repo"
cargo build --locked --offline --release --target x86_64-pc-windows-gnu -p armr-runtime -p armr-audio-host
cargo build --locked --offline --release --target x86_64-pc-windows-gnu -p armr-cli --features import-apk
extra=()
if [[ -n "${ARMR_BOOST_INCLUDE:-}" ]]; then extra+=("-DBoost_INCLUDE_DIR=$ARMR_BOOST_INCLUDE" -DBoost_NO_BOOST_CMAKE=ON); fi
cmake -S native-runtime/win/aarch64 -B "$build/host" -G Ninja -DCMAKE_BUILD_TYPE=Release \
 "-DCMAKE_TOOLCHAIN_FILE=$ARMR_CROSS_TOOLCHAIN" -DARMR_WINDOWS_CROSS_HOST=ON \
 "-DISOMR_DYNARMIC_SOURCE=$ARMR_DYNARMIC_SOURCE" "-DARMR_WINDOWS_INCLUDE=$ARMR_WINDOWS_INCLUDE" \
 "-DARMR_WINDOWS_LUA_INCLUDE=$ARMR_WINDOWS_LUA_INCLUDE" "-DARMR_WINDOWS_DLL_DIR=$ARMR_WINDOWS_DLL_DIR" \
 "-DARMR_WINDOWS_RUST_LIB=$target/x86_64-pc-windows-gnu/release/libarmr_runtime.a" "${extra[@]}"
cmake --build "$build/host" --target ArmrCtrEntryProbe --parallel "${ARMR_BUILD_JOBS:-2}"
printf 'Windows native host: %s\nWindows launcher: %s\nWindows execution is a separate gate.\n' \
 "$build/host/ArmrCtrEntryProbe.exe" "$target/x86_64-pc-windows-gnu/release/armr.exe"
