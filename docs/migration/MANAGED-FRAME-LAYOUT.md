# Nested Android FrameLayouts, rendered from the app

In the extracted Linux package:
```sh
./Try-Managed-APK.sh prepare examples/managed_lantern/tiles.apk "./Tiles"
./Try-Managed-APK.sh run --trusted-owned-apk "./Tiles" --show-view
./Try-Managed-APK.sh run --trusted-owned-apk "./Tiles" --int-extra mode 1 --capture-view ./reordered.bmp
```
On Windows the corresponding `Try-Managed-APK.ps1` takes `-Apk` and `-NewLibrary`, then `-Library`, `-RunTrustedOwnedApp` and `-ShowView` or `-CaptureView`; to exercise a different layout supply `-ExtraName mode -ExtraValue 1`. The Windows program was cross-built, not executed here.

The actual managed Android app constructs a centered 200×120 teal FrameLayout on a dark root, anchors a red 80×50 View to the group's lower right, and adds a translucent yellow stripe to the root. Mode 1 removes and re-adds the group above the stripe. Mode 2 removes only the red tile. Mode 5 creates a green child wider than its own group; the green is clipped to the group. The program, not the host launcher, defines the dimensions, colors, tree, and order. No prior screenshot or app-specific draw routine is used.

The Rust DEX backend admits exactly base View, FrameLayout and its three-argument LayoutParams here. It implements addView(child,params), removeView(child), explicit size/MATCH_PARENT, supported physical gravities, child order, nested ancestor clipping and straight-alpha sRGB software composition over an opaque root. Duplicate/cyclic parentage, WRAP_CONTENT, unsupported gravity and dependence on an unknown root theme are refused. Bounds limit object count, target dimensions and total overdraw. This is not general XML inflation, text, density/RTL policy, touch, animation or hardware-accelerated Android UI.

The user-requested file is a new BMP; existing files are not overwritten. The optional presenter receives one fixed-size RGB24 image over a pipe, never an app-controlled pathname or command. Linux verifies the entire initial SDL framebuffer when it has the expected size. Window resize scales the fixed logical viewport; it is not Android configuration-change handling. The user may close the window normally. The offscreen Linux test rendered and independently compared all 230,400 pixels for each of four compositions; it is not a physical-display or native Windows execution test.

References: [Android FrameLayout](https://developer.android.com/reference/android/widget/FrameLayout) and [its LayoutParams](https://developer.android.com/reference/android/widget/FrameLayout.LayoutParams).
