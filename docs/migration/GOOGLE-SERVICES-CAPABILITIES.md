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
| Game-specific wrappers | Only explicit, reviewed offline behavior is supportable. | Not all titles use UMP. An existing per-title vendor CMP profile reports workflow completion independently; this checkpoint neither validates it nor establishes that user consent was obtained. |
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
