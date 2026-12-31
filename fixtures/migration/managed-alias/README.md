# ED: open a managed Android Activity through its real launcher alias

An Android app can put its MAIN/LAUNCHER filter on an exported alias instead of the Activity class itself. A class called the same thing as the alias need not exist. The Rust installer now recognizes one unambiguous, explicitly public, enabled alias with exactly that filter, and executes its earlier same-package Activity. A non-launcher target's theme and content stay the target's. It does not make private Activities independently launchable. See the [Android contract](https://developer.android.com/guide/topics/manifest/activity-alias-element). No auto-execution: inspecting or preparing a supplied APK does not run it.

**Proof on Linux.** Google aapt2 compiled the manifests. The unchanged AOSP ApiDemos LinearLayout4 Activity, XML and colors, packaged inside our owned wrapper with a public alias instead of a direct entry, was refused by EB. ED's normal prepare/run opened it and drew the four colored panels; all 230,400 pixels matched the baseline direct launch. The untouched stock AOSP inputs and reproduction tools are in examples/aosp_weighted/ (use --entry-case public-alias). This is the original AOSP screen, not the entire ApiDemos Android app.

Separately, our actual D8-compiled Notice Board activity was refused on EB with the alias. On ED it opened from a new library, with and without an extra private inactive sibling, and rendered the right-aligned two-line Arabic notice. Both outputs matched the direct baseline at every pixel. Three direct-route controls stayed intact: the ordinary Notice Board APK, the unchanged publisher-built SmallestAPK, and our previously supported multi-activity/BundledScreens AOSP package. The owned native ARM64 game also completed 449 in-game checks and its normal scripted shutdown. The Rust package crate passed 15 tests. This version changes package admission and not native graphics or audio.

Eleven unsupported variants were refused by normal prepare before creating their library: alias private, alias disabled, target declared too late, missing target, permission on alias, permission on target, multiple exported aliases, disabled application, extra service, absent launcher filter, and an extra data constraint on the filter. NativeActivity remains on its separately checked path; permission-bearing or cross-package launches remain unsupported. This is not a general intent resolver, system service, Android desktop, hot-swappable icon system, or Play-service provider. Windows CLI is a genuine x64 cross-build but Windows launch has not been observed here.

### Try it from the extracted Linux development package
    ./Try-Managed-APK.sh prepare examples/launcher_alias/ApiDemos-Alias.apk ./my-alias
    ./Try-Managed-APK.sh run --trusted-owned-apk ./my-alias --capture-view ./screen.bmp

For the second example, use examples/launcher_alias/Notice-Board-Alias.apk and add --int-extra mode 10 before --capture-view. Original code, colors and sheet are unchanged. Windows equivalents use Try-Managed-APK.ps1. There are no account, network or proprietary Google-service dependencies for these samples.

Checkpoint ED descends directly from working EB. An **experimental**, separate EC graphics comparison reduced driver calls but did not demonstrate a frame-rate gain; it has not been incorporated here.
