# ARMR migration — first use

**Local combined source:** see [the current handoff and manual game launch](LOCAL-HANDOFF.md). The following historical fixture instructions are useful for comparison, not a description of current product support.

> **Plan revision 2.0 (2026-12-25).** Read [RUST-MIGRATION-PLAN.md](RUST-MIGRATION-PLAN.md)
> first: it reviews the earlier plan, sets the milestones, and explains the
> new real sound output (`crates/armr-audio-host`) and the Linux port
> ([LINUX-PORT.md](LINUX-PORT.md)). The fixture-only commands below are still
> valid as tests, but they are not how games run.

**This branch is a Rust migration work in progress, not a general-purpose Android player.** The original Windows C++ build remains available unchanged through the existing instructions. Do not overwrite a working installation or its user data.

## Source/build
```sh
git clone --branch rust-migration https://github.com/AH64-dll/armr.git
cd armr
rustup toolchain install 1.85.1 --profile minimal --component rustfmt --component clippy
cargo test --locked --workspace --all-targets
cargo run --locked -p armr-cli -- doctor
cargo run --locked -p armr-cli -- list-profiles games
```
These default commands do not execute an Android application, load an external provider or download game files. Build dependency downloads come only from the pinned Cargo lockfile and toolchain.

## Explicit local package inspection/staging
```sh
cargo run --locked -p armr-cli --features import-apk -- manifest-apk /path/to/authorized.apk
cargo run --locked -p armr-cli --features import-apk -- stage-apk --authorized-local-apk /path/to/authorized.apk /path/to/new-staging-directory
```
A fresh destination is mandatory; old payloads and save data are never overwritten. A valid `COMPLETE` receipt plus absence of `INCOMPLETE` means the selected local entries were CRC/length checked, **not** that the APK signature or contents are trustworthy. Plain APK stored/DEFLATE entries only; split merging, OBB transforms, Java/Android framework and general package launch remain incomplete. Use only authorized packages.

## Opt-in native synthetic execution (Linux)
See [native Dynarmic build](../../native/dynarmic-ffi/README.md) and [synthetic fixture gate](../../xtask/check_owned_linux.sh). The optional native path compiles the pinned external JIT and executes self-authored bounded ARM64 fixture code from Rust-managed guest memory. The real guest functions, selected bionic imports, JNI, pbuffer and input/lifecycle tests are separate from all-app compatibility and are **not** a security sandbox. Do not point a test runner at an arbitrary downloaded APK or ELF.

C3 adds a narrowly allowlisted native lifecycle canary: after the original synthetic fixture is built from its checked-in source and staged with the explicit command above, `armr run-owned-activity --trusted-owned-fixture /path/to/new-staging-directory` (root CLI built with `native-activity-fixture` and `import-apk`) verifies that exact ELF and runs the headless CPU-memory lifecycle. See [QA fixture instructions](../../fixtures/migration/native-activity/README.md); arbitrary, modified or unrecognized payloads are refused. Separate software EGL canary tests demonstrate guest drawing, but not a playable game or native window.

Windows native linking/runtime, visible window and physical GPU/audio are independent gates; a Rust Windows target type-check does not prove native Windows playback. No official Game/Google integration is claimed.

## Legacy profile copy editor

`armr profile-copy-edit games/ctr.profile /path/to/new.profile name "My copy"` edits one allowed metadata setting (name, desc, render_timeout 1–86400, host_inflate true/false) in a fresh copy, retaining existing comments, unknown fields and original CRLF/LF where possible. It never executes profile command fields or replaces the source/another destination. Publication uses a same-directory no-clobber hard link, so a filesystem without hard-link support refuses. On Unix, new copies are private by default (0600 or stricter umask); Windows uses the trusted parent ACL. Use a trusted ordinary parent and keep the working legacy profiles untouched.

The optional `run-owned-graph --trusted-owned-fixture <stage>` and `launch-owned-graph` require the exact source-owned five-entry package from the documented fixture recipe. They verify both admitted ELF digests, exact manifest/receipt and two assets, and exercise the true dependency TLS/constructors/JNI lifecycle, normal and canceled teardown. No general APK execution or APK signer proof is implied.

The optional stage classifier `classify-owned-stage --trusted-private-stage <stage>` checks only the existing exact fixture recipes without running any guest. For the shared Activity-worker canary, build the root CLI with `supervised-worker-activity,import-apk` (includes worker-activity-fixture). The exact source-owned worker stage is then classified as `worker_activity`; `run-owned-worker-activity --trusted-owned-fixture <stage>` or the fixed supervisor `launch-owned-worker-activity` checks the pinned ELF, exact manifest and receipt before actual native lifecycle execution. It verifies genuine worker JNI attachment, normal/implicit detach, save/restore and canceled cleanup; unused assets are not read. Follow the original source recipe in [activity ABI fixtures](../../crates/armr-android/fixtures/activity-abi/README.md). Do not change allowlists for other payloads.

## Optional offline local test bundle (Linux x86-64)

If you have already built the pinned trusted native translator and original CPU fixture using the instructions above, you can make a separate new local canary folder without changing an installation:

```sh
python3 xtask/build_owned_linux.py --trusted-wrapper /path/to/libarmr_dynarmic_owned.so \
  --wrapper-sha256 EXPECTED_HASH_FROM_YOUR_BUILD \
  --trusted-owned-elf /path/to/libarmrfixture.so --out /path/to/new-canary --verify
/path/to/new-canary/Start-Owned-Activity.sh
```

Omit `--verify` to build/stage only (no guest execution until you start the launcher). This accepts only the original exact native ELF SHA, does not fetch toolchains, SDKs, games or credentials, and does not overwrite existing folders. Cargo dependencies must already be available per the pinned lockfile. Use a trusted private parent and a trusted local build environment. `BUNDLE.json` identifies checked source and payloads; the start script rechecks its two exact native binaries against locally recorded digests. The folder is not a signed release, portable OS sandbox, general APK runner or hardware test. System native runtime dependencies may still be required.

For the actual native host manual smoke steps, see [USER-SMOKE.md](USER-SMOKE.md).

For exact current remote checkpoint, test results, remaining blockers, and the six parallel review lanes, read [PROGRESS.md](PROGRESS.md) and [RUST-MIGRATION-PLAN.md](RUST-MIGRATION-PLAN.md).

### Unified exact owned-stage route (not arbitrary APK support)

For the original **known, source-built fixtures only**, after explicit private
staging, `armr classify-owned-stage --trusted-private-stage <stage>` reports
the exact eligible canary without execution. Then use:

```sh
armr launch-owned-stage --trusted-owned-fixture <stage> 20000
```

Build features `supervised-worker-activity,import-apk`; `run-owned-stage` is
the equivalent direct headless canary diagnostic. Optional direct-child
supervision is not OS sandboxing and does not admit arbitrary files. The
selector repeats every selected original fixture admission before entry;
unknown or tampered stages fail. Known EGL original fixture needs the optional
desktop/offscreen native backend and is explicitly refused by the headless
selector, with no CPU fallback. Java→NDK asset fixture reads the two exact
source-owned assets, not a general Android class or service provider.

For the source-pinned Linux owned canaries, the [one-command native Linux
acceptance matrix](coverage/owned-linux-matrix.md) archives exact reviewed
source, builds locally offline with supplied trusted toolchain/bridge, and
records actual bounded verification results and digests. The separate
[shared Activity+worker+media source canary](../../native/angle-ffi/fixtures/shared-activity/README.md)
checks actual combined ARM64 guest execution in software Mesa, not hardware
or general Android application admission.
