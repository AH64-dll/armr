# Owned resource table

`resources.arsc` contains only the authored strings, integers, and booleans
under `res/`; `AndroidManifest.xml.bin` is linked from the neighboring source
manifest. Both were compiled and linked by Debian's AOSP AAPT2 2.19 (package `aapt` 1:14~beta1-3), with
`android-framework-res` from the same signed package source, as a compile-time
framework include. No framework, third-party APK, or compiler is bundled.
`stable-ids.txt` fixes the resource IDs independently of source declaration order.

Regenerate with your own AAPT2 and SDK `android.jar` or compatible AOSP framework
resource APK:

```
python3 tests/game/resources/compile.py --aapt2 /path/to/aapt2 --framework /path/to/android.jar
```

The observable guest queries actual resource IDs/references: the Unicode title,
empty title, styled string, negative integer and true/false booleans. The
neutral/default configuration uses base values, not French variants; a
French-only item is unavailable. `getString` strips style; `getText` refuses
styled spans rather than inventing them.

The manifest's version name, min SDK and target SDK are now actual static
references to invariant base values (`1.0.7`, `24`, `31`). The package metadata
reader refuses dynamic references, foreign IDs, wrong types, configured variants
and unresolved explicit SDKs rather than using the default for an omitted
attribute. AAPT2 rejects nonliteral versionCode/versionCodeMajor; those fields
remain literal. The separate direct NativeActivity admission retains its strict
literal SDK policy. Full configuration selection, split merging, system
resources, formatting, managed execution and Google Play services remain
unsupported. `Resources.getConfiguration`, `Context.createConfigurationContext`
and `Resources.updateConfiguration` refuse explicitly rather than claim to
select unavailable Android configurations.

U additionally links the real android:enabled=@bool/feature_enabled
application declaration into normal and optional mixed manifests. The
guest reads this boolean via actual JNI ApplicationInfo.enabled. A separate
original AAPT2 manifest using the false invariant bool resolves false;
a bool with a French variant cannot prove invariant metadata and remains
unresolved. This is the declared enabled value, not a real device's
package/user override; no disabled app was launched. Narrow Java/NDK
locale resource selection is described in the S configuration document.
