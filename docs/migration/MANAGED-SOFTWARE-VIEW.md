# Show a Java Android app's first View

ARMR can now run a narrow UI pattern that uses ordinary compiled DEX, not a special hook in a game profile. A Java Activity constructs one or more base Android Views, assigns their backgrounds, and selects one with Activity.setContentView(View). Changing the selected View changes the image; changing a detached one does not. Replacing the content swaps the selected object, not a pre-recorded screenshot.

Linux, from an extracted package:
```sh
./Try-Managed-APK.sh prepare examples/managed_lantern/swatch.apk "./Color studio"
./Try-Managed-APK.sh run --trusted-owned-apk "./Color studio" --show-view
./Try-Managed-APK.sh run --trusted-owned-apk "./Color studio" --int-extra choice 2 --capture-view "./My swatch.bmp"
```

Windows (x64 build, not executed here):
```powershell
.\Try-Managed-APK.ps1 -Apk '.\examples\managed_lantern\swatch.apk' -NewLibrary '.\Color studio'
.\Try-Managed-APK.ps1 -Library '.\Color studio' -RunTrustedOwnedApp -ShowView
.\Try-Managed-APK.ps1 -Library '.\Color studio' -RunTrustedOwnedApp -ExtraName choice -ExtraValue 2 -CaptureView '.\My swatch.bmp'
```

Choice 0 is terra-cotta, the default is teal, 2 updates the displayed View to yellow; the signed integer extra `argb` changes the default teal. Choice 3 finishes the Activity, so there is no current View to present. Choice 4 leaves a translucent background; ARMR refuses it rather than assuming an Android theme. Choose a new filename for a capture. The guest gets no host pathname or process-launch ability. Closing the preview closes the presenter; it does **not** inject Android lifecycle or input events.

The generic launcher creates a local library without executing the APK. The user separately authorizes running the guest. Headless capture needs no GPU, SDL or viewer. The optional Rust presenter runs on the user's explicit `--show-view`, using the real guest's color. Linux uses a resizable SDL2 software-rendered window; Windows uses system Win32/GDI. On a headless Linux box, `SDL_VIDEODRIVER=offscreen ARMR_VIEW_CLOSE_MS=200` exercises actual SDL rendering, pixel readback and exit without claiming physical display. Desktop mode otherwise stays open until window close. Frame captures are 640×360 24-bit BMPs.

This is one opaque full-content View, not an Android UI framework: no arbitrary View subclasses, widgets, text, layouts, touch dispatch, accessibility, theme, animations, compositor, or nested View hierarchy. A destroyed Activity has no capture. No commercial, Play-services, hardware-speed or Windows-execution claim.

API references: [Android View](https://developer.android.com/reference/android/view/View), [Activity.setContentView](https://developer.android.com/reference/android/app/Activity#setContentView(android.view.View)), [DEX instruction format](https://source.android.com/docs/core/runtime/dalvik-bytecode).

CP also supports [nested FrameLayouts with gravity and clipping](MANAGED-FRAME-LAYOUT.md).
