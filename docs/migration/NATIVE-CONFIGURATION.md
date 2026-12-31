# Native NDK configuration boundary

The official Android NDK native_app_glue initializes its configuration with
`AConfiguration_new` + `AConfiguration_fromAssetManager`, queries all ordinary
qualifiers in its debug log, refreshes on APP_CMD_CONFIG_CHANGED, and deletes
the object on worker exit. ARMR's Rust runtime now implements that opaque
object lifecycle and all 22 NDK scalar/locale getter entry points.

This is the package's **default-only resource configuration**, not a real
Android device configuration. The resource reader does not perform qualifier
selection, so fromAssetManager snapshots the neutral values it actually
supports. Unknown qualifiers (including current SDK, screen orientation,
dimensions, density, locale, MCC/MNC, UI mode and hardware presence) are zero
(unset/default); density zero is DENSITY_DEFAULT, not a claimed calibrated
160dpi or the distinct density-resource wildcard. The previously documented
application target SDK and virtual display metrics remain separate APIs and
are not repurposed to claim a device configuration. Language and country
each write exactly two zero bytes, with no third terminator.

Only a live AAssetManager issued by the validated JNI fromJava path is
accepted. Legacy guest-supplied/borrowed asset tokens are not accepted as
configuration authority. Configuration handles are process-local, monotonically
issued opaque tokens with a 1,024-live-object bound; deletion and runtime
shutdown reclaim their registry state. Unknown, expired and foreign tokens
are rejected. Creation at the limit returns NULL. Deleting NULL is harmless.
No raw host pointer is passed to guest code.

No setters, copy/diff/match/isBetterThan qualifier logic, Java Configuration
object, device enumeration or Android locale/density selection is implied by
these imports. The supported scope is the lifecycle and documented
read-only/default snapshot APIs required by the native_app_glue worker and
neutral getters. Actual hosted and physical-device behavior must be reported
separately.

Reference: installed NDK r27d `android/configuration.h` and unchanged
`sources/android/native_app_glue/android_native_app_glue.c`.

## S: explicit restricted launch locale

An optional host launch variable `ARMR_RESOURCE_LOCALE=fr-CA` selects
two lowercase ASCII language letters and optionally two uppercase ASCII
region letters (`fr`, `fr-CA`, `de-DE`). No environment setting means
neutral/default selection, regardless of ambient host LANG. Invalid syntax
is rejected. The choice is immutable for the launched host process. The
same parsed choice serves Java package Resources lookups and actual NDK
AConfiguration_fromAssetManager snapshots; AConfiguration_new by itself
is still neutral. Device, screen, SDK, script, night, density and other
qualifiers remain unspecified. Java Configuration object/mutation APIs
remain explicitly unavailable.

The bounded real resources.arsc reader accepts only base-package scalar
string/integer/boolean values and pure two-letter locale configurations.
For each local static reference in a lookup, exact language/region wins,
then language-only, then neutral. Configured variants never become proof
of configuration-invariant manifest metadata. No script/three-letter
locale selection, arbitrary regional sibling fallback, split/overlay,
dynamic/framework references, or complete Android locale matching.
Unrelated qualified variants (e.g. fr-night) are not selected.

The original Signal Garden AAPT2 package actually calls JNI getString,
getInteger and getBoolean, follows a local static resource alias and
compares the actual NDK two-byte language/region outputs with adjacent
canaries. Neutral: Signal Garden, int17/false; fr-CA: Jardin des signaux CA,
int29/true; fr-FR: Jardin des signaux, int29/true; de-DE: neutral title,
int17/false. Language-only French resources are unavailable for neutral
and German; neutral fallback remains present, French-night variant
does not replace the neutral value. Old R ignored explicit fr-CA and
returned neutral; new S used the actual compiled resources. Four real
native runs rendered and shut down. No managed Android device implied.
