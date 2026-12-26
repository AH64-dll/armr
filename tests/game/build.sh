#!/usr/bin/env bash
# Builds the test game with the Android NDK into tests/game/build:
#   package/      the contents of the package
#   testgame.apk  the package that armr imports
# The NDK is taken from ANDROID_NDK_HOME, or the newest one in the Android SDK.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

ndk="${ANDROID_NDK_HOME:-}"
if [[ -z "$ndk" ]]; then
    ndk="$(ls -d "${ANDROID_HOME:-$HOME/Android/Sdk}"/ndk/* 2>/dev/null | sort -V | tail -n1)"
fi
compiler="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android24-clang++"
[[ -x "$compiler" ]] || { echo "Android NDK not found; set ANDROID_NDK_HOME" >&2; exit 1; }

rm -rf build/package build/testgame.apk
mkdir -p build/package/lib/arm64-v8a build/package/assets
"$compiler" -std=c++20 -O2 -Wall -Wextra -Werror -fPIC -shared \
    -Wl,-soname,libarmrtest.so -Wl,--no-undefined -static-libstdc++ \
    src/game.cpp -o build/package/lib/arm64-v8a/libarmrtest.so \
    -landroid -lGLESv2 -lOpenSLES -llog -ldl
cp assets/* build/package/assets/
(cd build/package && python3 -m zipfile -c ../testgame.apk lib assets)
echo "Built tests/game/build/testgame.apk"
