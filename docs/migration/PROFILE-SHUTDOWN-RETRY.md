# EA: retryable shutdown at the app-profile level

DZ made native Bionic teardown refuse an orderly close when another thread still owns guest thread storage. The app-profile wrapper, however, discarded its main CPU session and detached its load thread before forwarding that request. It then refused the owner's second shutdown, even after the real foreign attachment had gone away. At that point a fresh raw guest attachment was still allowed.

Rust now records the completed profile-close stages: guest finalizers, native quiescence, main detach, final Bionic close. A retry cannot run finished stages again, switch to a different close mode, enter the retired main session, or come from another owner. The Bionic layer still makes the final independent ownership check. The platform and translator callbacks remain native.

**Reproduction:** generate the repository's self-authored `fixtures/migration/bare_guest.py` ELF to a new path. Compile `fixtures/migration/profile-lifecycle/profile_gate.cpp` as the main of the same-revision ArmrBionicFilesSmoke host and pass that ELF. Run using offscreen SDL and software GLES. The control loads and initializes the real native profile, calls the guest add7 export (19+31+7=57), then holds a second host thread attached while the owner requests a normal close. No guest code is executed after teardown.

| Native Linux result | First close with foreign attachment | Retry after detach | New raw attach afterward |
|---|---|---|---|
| DZ pre-fix | correctly refused | incorrectly refused: profile runtime is not attached | incorrectly accepted |
| EA | refused: attached=1 | succeeded | rejected: guest thread admission is closed |

On the closing EA profile, a changed shutdown mode and an attempted call to the previously working guest export were both refused. The normal mode could still be retried. This verifies the genuine high-level host path, not just a unit-test mock.

**Regression:** 175 Rust runtime tests; two unchanged independent Android apps (Sokol clear, 890 rendered guest frames and clean shutdown; raylib Snake, 204 and clean shutdown); owned ARM64 app, 449 in-game checks and scripted shutdown; real OpenJDK 21 desktop JNI fixture with four simultaneous worker threads. The 1280×720 offscreen Sokol surface and host output were uniform expected red/green phases, and Snake's board, dark-blue snake and sky-blue food colors were present. Frame counts depend on scheduling and are not FPS comparisons.

This is a private/local Linux software-rendering check. Windows execution, physical audio/graphics and real commercial titles are separate. No certified Play services or new Google provider support.
