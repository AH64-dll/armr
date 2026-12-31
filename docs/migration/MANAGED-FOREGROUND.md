# Run an owned managed Activity through its actual foreground callbacks

ARMR's bounded Rust-managed DEX route now admits and runs a direct Activity's
onStart, onResume, onPause and onStop overrides. This lets an Activity which
creates its UI in onResume actually put a frame on screen. The same APK was
rejected at preparation on CR, before it had executed anything.

From an unpacked Linux package:

    ./Try-Managed-APK.sh prepare examples/managed_lantern/foreground.apk "./Foreground"
    ./Try-Managed-APK.sh run --trusted-owned-apk "./Foreground" --show-view
    ./Try-Managed-APK.sh run --trusted-owned-apk "./Foreground" --int-extra close 3

Use the corresponding Try-Managed-APK.ps1 Prepare and Run commands on
Windows (cross-built, not run here). Nothing executes in the prepare step.
The source variant is foreground in
fixtures/migration/dex-activity/build_d8_app.py. The separate no-parent.apk
fixture is intentionally broken.

| Finish requested by the app | Actual app callbacks observed |
|---|---|
| none | create, start, resume; the guest builds a blue View in resume |
| create | create, destroy |
| start | create, start, stop, destroy |
| resume | create, start, resume, pause, stop, destroy |

All 230,400 pixels of its 640×360 captured image and actual Linux offscreen
SDL framebuffer agreed with the app's specified RGB (50, 87, 165).
A separate app omitting super.onResume was refused, with no output image.
Earlier apps that finish in onCreate retain their direct destroy path.
The published active CLI phase for a non-finishing app is now resumed,
rather than the older created. The bounded interpreter shares one instruction
budget across all callbacks. It does not call guest method names on a timer
or fabricate callbacks for an app which never reached that phase.

This remains a one-shot managed launch: leaving it resumed is not a running
Android event loop. Closing the optional presenter currently closes the host
preview, not the guest Activity. Arbitrary Android framework, backgrounding,
system-driven restarts, hardware input, configuration relaunches and Play
services are not supplied by this change. Linux verification was offscreen;
Windows hardware testing is still required.
Reference: [Android Activity](https://developer.android.com/reference/android/app/Activity)
and [the Android lifecycle](https://developer.android.com/guide/components/activities/activity-lifecycle).
