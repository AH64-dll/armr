# Google services: what the native host actually provides

The host can tell an app a service is **missing**. That is useful only if
the app supports an offline mode. It is not an implementation of the
service. This note scopes the M7 checkpoint; it does not expand the release
claims or certify any commercial title.

| Consumer / path | Offline behavior | Boundary |
| --- | --- | --- |
| GoogleApiAvailability / Light; legacy GooglePlayServicesUtil / Light | Recognized context-only and minimum-version availability calls return SERVICE_MISSING (1), not SUCCESS (0). | Matching class, kind, method and descriptor only. No package is installed. |
| Bare native host with no shared profile file | Rust embeds the shared absence table as the fallback; a data-root or per-game rule still wins for configurable answers. | A real external JVM backend does not automatically receive the embedded or on-disk shared **offline** table. Desktop JNI is not Android DEX execution. |
| UMP ConsentInformation | Status UNKNOWN; no ads, no consent form. A supported failure proxy gets a local no-provider FormError (INVALID_OPERATION = 3); a missing listener or full callback queue leaves a pending unsupported-operation exception. | No success callback, consent UI, identity, or choice is invented. The enum-valued privacy-options API and all arbitrary SDK methods are not verified. |
| AdvertisingIdClient.Info / supported vendor wrapper | Existing native-only fallback exposes no real ID; limit-ad-tracking is true. The vendor wrapper also reports its ID is invalid. | This is a conservative unavailable-host answer, not an Android settings read. No account or identifier is used. |
| Game-specific wrappers | Only explicit, reviewed offline behavior is supportable. | Not all titles use UMP. BZ removes the historical title-specific completion override. A service is not a stand-in for the user, and no consent is inferred when a provider is missing. |
| Account sign-in, cloud save, achievements, real purchases/billing, licensing, device integrity | No provider in the native host. | Unsupported; never report success or fabricate credentials, entitlements or device certification. No Google SDK, game, account, or keys are distributed. |

**Evidence and reproduction.** The Rust policy tests include wrong-class,
wrong-signature, missing-provider, backend-selection, precedence and
conservative-default controls. Run
`cargo test --locked -p armr-runtime --lib`.
The self-authored Android client in `tests/game/src/play_services_probe.hpp`
runs as part of the Linux test game. It queries modern and legacy availability
through guest JNI without a shared profile file, rules out inferred
consent/advertising permission, uses different handles for success and
failure, and checks the diagnostic *after* the requesting local frame is gone.
With the documented native tools and NDK: run `xtask/linux_core.sh`,
`tests/game/build.sh`, then `tests/game/run.sh`. These are native-only
fixture checks, not tests against Google. Windows native build or Rust unit
success is not a Windows equivalent of the Linux guest-game fixture.

**What would change the conclusion?** The APK inspector recognizes the
presence of classes.dex/multidex, but does not execute them. Before claiming
managed-app support, a separately scoped runtime should execute an owned
DEX-only class/Activity on each host, then demonstrate Android class loading,
JNI callbacks, lifecycle, packages and service IPC with owned fixtures.
Only a *real*, permitted provider could then be tested for a named service
with explicit user authorization. Running a desktop JVM or installing microG
files alone is not this evidence. Keep “unknown”, “unavailable”, and
“authorized successfully” as three distinct, testable states.

Sources: [availability and ConnectionResult](https://developers.google.com/android/reference/com/google/android/gms/common/ConnectionResult),
[official UMP interface](https://developers.google.com/admob/android/reference/privacy/com/google/android/ump/ConsentInformation),
[FormError codes](https://developers.google.com/admob/android/reference/privacy/com/google/android/ump/FormError.ErrorCode),
[Android runtime](https://source.android.com/docs/core/runtime).

### Local native package metadata

The native host handles zero-flag `PackageManager.getPackageInfo`,
`getApplicationInfo`, and `Context.getApplicationInfo` for the current
package. It reads Android's binary XML once per VM from the read-only guest
mount, caps it at 8 MiB, and checks its package ID against the launch
profile. Missing, mismatched, unsupported, and malformed manifests do **not**
produce a fabricated version or target SDK. An absent package such as
`com.google.android.gms` raises `NameNotFoundException`; nonzero flags for
the owned package are not silently accepted. This applies to both the legacy
integer signatures and the API 33 `PackageInfoFlags` / `ApplicationInfoFlags`
overloads: `of(long)` and `getValue()` preserve all 64 bits, including bits
above 31. Null flag objects do not mean zero flags.

Covered fields are package name, version name/code/major, long version
code, min/target SDK, the guest data directory, and the mounted arm64
native-library directory. New empty package records do not inherit metadata
from the current title. The native host expands the base APK into a directory:
it exposes no real APK path for `ApplicationInfo.sourceDir` and cannot
enumerate Android split-install state. These records are read-only projections,
not a complete PackageManager, mutable Android object cache, DEX executor,
or Google service implementation. A resource-referenced version string is reported as unresolved by resource ID;
only that field is unavailable, not the independently parsed SDK or package.

The native host does not have an Android permission grant database or Binder
caller identity. `Context.checkSelfPermission`, `checkPermission`,
`checkCallingPermission`, `checkCallingOrSelfPermission` and the package
manager's `checkPermission` explicitly deny, including for the launch package.
This prevents an unknown-int fallback (`0`) from masquerading as a microphone,
account, or other grant. It does not change the separate guest mount or audio
backends and is not an implementation of Android permission prompts. No signing data, permissions, account,
billing response, or certification is inferred.

The project-owned guest includes its own AAPT2-compiled binary manifest and
resource table generated from `tests/game/AndroidManifest.xml` and the adjacent
`resources/res` source. Its JNI path resolves resource-backed version `1.0.7`
(not the profile's `1.0`), literal long version `8591169159`, and resource-backed
SDK 24/31,
and exercises an absent Google package. Run the normal import and game
workflow, not a Google login. Android field semantics:
[ApplicationInfo](https://developer.android.com/reference/android/content/pm/ApplicationInfo)
and [SDK defaults](https://developer.android.com/guide/topics/manifest/uses-sdk-element).

**AX update:** [two small headless DEX-only apps now execute real bytecode](HEADLESS-MANAGED-DEX.md) through an explicit pilot. Their supported framework calls cover Activity construction/onCreate/finish and local logging only. This removes a small execution prerequisite; it does not supply Binder IPC, Android accounts, Play services or attestation. The public Google availability behavior above remains unchanged.

BE now has real process-local native numeric parcels. An owned Android SDK app executes a 36-byte round trip, while a separate program needing a real Binder object API still fails before guest code. This is data serialization groundwork, not service IPC, account access, authorization, a GMS install or a change in the SERVICE_MISSING result. See [NDK data parcels](NDK-DATA-PARCELS.md).

BF verifies data-only Unicode/byte-array wire encoding and guest storage across actual restarts; it does not add remote Binder, provider credentials or Play authentication. See [the verified app workflow](UNICODE-PARCEL-SAVES.md).

## BZ: an unavailable consent screen cannot count as user consent

The native host now reports a Java UnsupportedOperationException for the three
recognized vendor consent UI/request methods in both checked instance and
static call families when there is no provider. A caller may catch this and
use its own offline path. This is not an affirmative or negative decision by
the user. The legacy profile no longer marks the flow complete, invents
completion notifications, or treats showing the form as a successful no-op.
An app that requires this UI may correctly remain unavailable until it has a
real authorized provider. No titles, account, advertising SDK, online service,
Google Play entitlement, or certification are bundled or exercised.

The same self-authored ARM64 APK terminated at the unsupported `showConsent`
call on BY. On BZ all three newly exercised requests delivered a catchable
Java exception, the original game finished all 366 checks, and its mixed
native/DEX-metadata variant finished 372. Actual existing Google-availability
queries still returned SERVICE_MISSING; UMP remained UNKNOWN. These are
local Linux host results. The legacy Lua files were parsed, not run against
the commercial title, and no Windows runtime or online Google claim follows.
