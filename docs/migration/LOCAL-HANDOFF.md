# Local source and the actual game-host path

This copy follows migration plan revision 3. The Rust migration is **not complete**. It combines the specialist work locally; no GitHub review or workflow run is required to try the result. Existing commercial profiles are not enabled by the synthetic game's results.

## Current checkpoint

See [28 December: integrated sources and hands-on app results](LOCAL-2026-12-28.md). The older reference run below is a baseline, not the newest result.

## What a local run actually showed

On the source at `02288ab3053ca5a1e5f654a9e32ca617efc18603`, we built the runtime, Rust CLI, audio helper and this repository's native ARM64 game. In a fresh temporary game library, `armr list` changed from not imported to ready after `armr import`. Then `armr run testgame --wait` ran to completion: 241 frames, two scripted touch events and 204 OpenSL queue callbacks. The real frame-120 framebuffer was 1280×720, with a green rectangle overlapping an orange rectangle against navy. Its BMP SHA-256 was `1d5af2dbc88fba99d831a78b3b25e15fa09aeb363678f49f9d44ac2c4d8e84ab`. Rendering was on Linux Mesa llvmpipe with no visible window, not a physical GPU or a Windows desktop. The queue count alone is **not** proof of sound at speakers.

The same product completed both with its original high heap (checked callbacks) and with a compact guest heap (all eight CPU sessions reported 36-bit page-table eligibility, identical captured pixels). This observes eligible paths, not a hit rate or an improvement to commercial frame rates. A validating profile can now set `heap_layout = compact`; the repository-owned game does. Existing commercial profiles retain legacy addressing by default. `ARMR_HEAP_LAYOUT=legacy` selects the old layout for comparison, `ARMR_NO_DIRECT_TABLE=1` keeps checked callbacks, and a numeric `ARMR_GUEST_HEAP_BASE` remains an explicit alternative. Do not combine the numeric and named overrides. Other games must be evaluated independently.

## Try the actual app, not a fake host

Build the supported native host as in [BUILDING.md](../BUILDING.md), including the Rust `armr` executable and audio helper. With a locally installed Android NDK, build the self-authored APK using `python3 tests/game/build.py`. On Linux, from the checkout root:

```sh
repo="$PWD"
build="$repo/native-runtime/linux/build"
session=$(mktemp -d)
mkdir -p "$session/tests/game" "$session/games"
cp -R "$repo/tests/game/games" "$session/tests/game/"
cp -R "$repo/games/lib" "$session/games/"
export ARMR_HOME="$session/tests/game" ARMR_BUILD_DIR="$build"
"$build/armr" list
"$build/armr" import testgame "$repo/tests/game/build/testgame.apk"
# Offscreen is explicit. Omit these three variables for a real desktop window.
export SDL_VIDEODRIVER=offscreen LIBGL_ALWAYS_SOFTWARE=1 ISOMR_ALLOW_SOFTWARE_GLES=1
export ARMR_REPORT_MEMORY_PATH=1 ISOMR_PRESENT_CAPTURE_INDEX=120
export ISOMR_PRESENT_CAPTURE_BMP="$session/frame120.bmp"
"$build/armr" run testgame --wait
cat "$ARMR_HOME/build/data/report.txt"
"$build/armr" list
```

This keeps captures, imported data and saves in the temporary session rather than overwriting a working installation. Offscreen needs an SDL build with its offscreen video driver and Mesa EGL surfaceless/pbuffer support. If the renderer cannot create a genuine surface, it reports an error rather than substituting a picture. Run a visible session on a real desktop for manual input; the two touches above came from the owned game script.

## Remaining limitations

* Supported profiles and self-authored packages are not universal arbitrary APK or Java/DEX execution. Public JNI slots and registered GL names are not complete Android or driver conformance. First-party C++ and external Dynarmic remain.
* Online Play services, account sign-in, cloud saves, billing and certified-device features still have no provider. Offline availability reports missing; missing consent cannot be used to grant permission. No Google components, credentials or game payloads are distributed.
* Actual Linux/Windows commercial gameplay, physical controller/keyboard, GPU presentation/audio, latency and title-specific startup/FPS remain separate owner-device gates. No certified-Play, protected-content, or general game support is implied.
* Performance traces from software rendering on a shared compiler host must not be used to predict a commercial game's speed.
