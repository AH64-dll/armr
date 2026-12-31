# Android ApiDemos: weights divide a real screen

The sample Activity, its exact XML layout and its color resources are unmodified from [Android's ApiDemos](https://android.googlesource.com/platform/development/+/87bfd07634f9b7d3ed0b491666180099d43f25ee/samples/ApiDemos/), pinned to revision `87bfd07634f9b7d3ed0b491666180099d43f25ee`. See `upstream/`, `SHA256SUMS`, and the Apache 2.0 license. The source paths are `src/com/example/android/apis/view/LinearLayout4.java`, `res/layout/linear_layout_4.xml`, and `res/values/colors.xml`.

This isn't the full ApiDemos APK: the build places that one unchanged screen in a single-Activity app with an explicit opaque black window background. The manifest and that background are ours. No picture of the Android screen is embedded. The app calls setContentView using the real compiled resource ID. Host pixels are evidence of ARMR rendering, not captures from Android hardware.

To make the APK, supply Android's aapt2, a framework resource APK with Android attrs/styles, and a JAR containing D8, plus a JDK on your path:

    python3 build.py --aapt2 PATH --framework PATH --d8 PATH --out screen.apk

Use a fresh output path. No Java framework shims ship in the APK. Optional controls `--control vertical` (2:1:1:1), `light`, `nomatte` and `unsupported` change package inputs only; the Java Activity remains identical. No commercial app or external service is involved.

### Ordinary bundled Java libraries and a private settings screen

DK also includes `BundledScreens.apk`: the same unmodified AOSP Activity, with Apache Commons Logging 1.2 packaged as **ordinary, unused app code** in the same DEX and a separate private settings Activity. Build the example above with additionally `--bundled-jar /path/to/commons-logging-1.2.jar --entry-case private-last`. The dependency comes from [Maven Central](https://repo.maven.apache.org/maven2/commons-logging/commons-logging/1.2/commons-logging-1.2.jar); original Apache notices are provided alongside. ARMR doesn't execute the library or the settings screen on a launcher start. The packaging does not claim compatibility with logging implementations, custom settings screens, or the complete ApiDemos app.

Use `Try-Managed-APK.sh prepare ./examples/aosp_weighted/BundledScreens.apk /path/to/new-library`, then `Try-Managed-APK.sh run --trusted-owned-apk /path/to/new-library --show-view`. In Linux cloud tests the viewer was SDL offscreen rather than a physical display. Windows is cross-built, not run.
