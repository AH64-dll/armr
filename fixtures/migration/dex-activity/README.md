# Owned DEX-only Android Activity / execution prerequisites

This original class has no ELF, JNI native entry, network, Google APIs, or
account use. Its real DEX v035 instructions invoke the Android Activity
superclass, log `ARMR_DEX_OWNED: onCreate executed`, call `finish()`, and
return. `OwnedActivity.java` describes the same operation; `build_fixture.py`
assembles the bytes and the existing binary Android manifest format directly.
It creates an **unsigned** fixture and does not install or run it.

```sh
python3 fixtures/migration/dex-activity/build_fixture.py --out /tmp/armr-owned-dex-new
armr inspect /tmp/armr-owned-dex-new/owned-dex.apk
```

Expected diagnostic:
```
code_kind=dex_only prerequisite=bounded_managed_route_unchecked manifest_metadata=checked manifest_has_code=Some(true) dex_header=checked dex_checked=1/1 bytecode=not_verified activity_execution=not_attempted
```

The preflight checks a bounded root manifest and DEX ZIP payloads (size and
CRC), DEX magic/supported header formats, fixed-table and map bounds,
and the DEX Adler32 content checksum. It caps any one DEX entry at 16 MiB and
all inspected compressed/uncompressed DEX bytes at 32 MiB (up to 64 entries).
This does **not** verify DEX instructions, class resolution, Android package
signatures, authenticity, security, or application launchability. Versions or
payloads outside the structural/size limits are unknown, not silently valid.
Mixed ARM64+DEX archives are identified separately; an exact native profile
entry library still imports as before. Nested split APKs are not recursively
diagnosed by `inspect`.

## Actual local observations (I baseline and preflight candidate)

The I CLI inspected the sample as a ZIP with DEX and no native libraries, but
its import for a native profile entered staging and eventually suggested
obtaining the ARM64 variant. The new CLI instead refuses before staging with
an explicit unavailable managed Android backend, and a forced DEX-only import
leaves a previous native payload and save marker unchanged. Ordinary malformed
DEX/manifest formats report malformed; unrecognized DEX formats report unknown.
An ARMR-owned native package with the DEX entry, the same native package with a
malformed DEX entry, and a supported native base with a separate DEX-bearing
split each still imported its exact original ARM64 root library and listed
Ready. This is import behavior, not a new DEX or mixed-game execution result.

The CLI accepts one package path, which can be a nested `.apks`/`.xapk`
bundle rather than only a monolithic APK. A further actual local bundle
with the original **DEX-only base.apk** first and a separate
`split_config.arm64_v8a.apk` containing the project-owned native ELF imported
its three files, preserved the DEX base's manifest, and staged the native
ELF byte-for-byte. Importing the standalone DEX base afterward with
`--force` was refused and preserved the staged ELF and save marker.
`Ready` in this flow means the selected profile root ELF is staged, not
a claim that a DEX-led Activity could execute. The split-shaped test was
not installed or independently validated as an Android split package.

The checked cloud toolchain and standard SDK/runtime locations had the Android
NDK and a desktop OpenJDK runtime, but no Android SDK platform `android.jar` or
DEX compiler, ART/dalvikvm/dex2oat/boot image, adb/emulator, Binder device or KVM
device. No Android runtime was downloaded. There has therefore been **no ART
verification or DEX Activity invocation** of this fixture. The observed
artifact passed the scoped ARMR preflight, not an independent Android verifier.

## What the next genuine execution gate requires

1. A permitted Android execution target: real Android hardware or a supported
   AOSP emulator/system image with ART, Android boot/framework libraries,
   application/package lifecycle, and service IPC. Merely having the NDK or a
   desktop JVM is insufficient. The current cloud lacks the checked runtime
   prerequisites; the user's Linux/Windows test environment may be suitable
   with an actual Android target.
2. Android SDK tools for an independent platform build and install:
   `android.jar`, Java compiler, D8, platform/build tools, and an explicitly
   authorized disposable test signing identity for the original APK. Verify the
   build against the real platform toolchain before installing. The unsigned
   fixture must not be represented as installable today. No real account,
   signing credential, Google component or certified device identity is needed
   for this owned offline canary.
3. On that genuine target, install the authorized owned sample, invoke its
   launcher Activity, observe the actual `ARMR_DEX_OWNED` log from `onCreate`,
   and confirm that the Activity finishes. This is the separate managed-app
   acceptance gate; reading bytes, parsing the class, or running an equivalent
   desktop Java class does not pass it.
4. Integrate a supported Android backend through an explicit ARMR execution
   path, with isolated app data, lifecycle and actual framework/service IPC;
   then prove JNI/native library bridging and graphics/audio/input on both
   hosts. Keep managed-required apps unavailable while that backend is absent.
   Google-dependent functions require a separate lawful compatible provider and
   verified supported behavior; never fabricate sign-in, purchases, entitlements,
   permission or certification.

Primary references: [DEX file format](https://source.android.com/docs/core/runtime/dex-format),
[Dalvik bytecode](https://source.android.com/docs/core/runtime/dalvik-bytecode),
[DEX instruction formats](https://source.android.com/docs/core/runtime/instruction-formats).

## Opt-in local managed pilot (AX)
The general inspector still never executes the APK. A separate headless Rust command can now execute this small owned app: `armr run-owned-dex --trusted-owned-apk /tmp/armr-owned-dex-new/owned-dex.apk`. The archive also contains the independently D8-compiled Paper Lantern example and its build recipe. See [what actually executed and what remains unsupported](../../../docs/migration/HEADLESS-MANAGED-DEX.md).
