# Route explicit user taps to the Activity's actual Java onClick

The same touchboard.apk refused by CS now runs its own declared Android
View.OnClickListener. The CLI sends ordinary logical screen coordinates, not
preselected view IDs, edit commands, or Java method names. The resumed app
installs the listener, receives the addressed View, and chooses what changes.
The listener may clear itself; a subsequent tap re-evaluates the current
tree. A guest-requested finish discards all later input.

    ./Try-Managed-APK.sh prepare examples/managed_lantern/touchboard.apk "./Tap board"
    ./Try-Managed-APK.sh run --trusted-owned-apk "./Tap board" --tap 320 180 --tap 320 180 --show-view
    ./Try-Managed-APK.sh run --trusted-owned-apk "./Tap board" --tap 69 49 --capture-view ./leaf.bmp

On Windows, the included PowerShell runner takes one -TapX and -TapY pair;
armr.exe run app supports repeated --tap X Y. Windows was cross-built, not
run on Windows. Linux coordinates refer to the logical 640x360 rectangle.
A maximum of 16 taps is accepted per launch. The current presenter is still
a preview of the resulting surface; it **does not route live mouse input**.

The same layout walker defines both pixels and hit-testing. The foremost
registered receiving View with a clipped region containing the point wins.
A cleared/nonclickable upper sibling does not mask a receiving sibling below
it; a parent's bounds constrain an oversized child. These are discrete,
single-finger click activations in a deliberately bounded routing model, not
all of Android MotionEvent dispatch, focus, interception, gestures,
transformed coordinates or accessibility. Only a directly declared Activity
listener, or null to clear it, is admitted; arbitrary callback classes and
synthetic successes aren't supported.

Verified from the actual Linux app and offscreen presenter: top once becomes
yellow; a second tap goes to the underlying tile; explicitly disabling the
upper listener lets the lower tile receive the first tap; (69,49) reaches the
clipped leaf while (70,49) and (110,10) don't; (199,100) misses and (200,100)
hits the lower tile. Six rendered cases each matched an independent 230,400
pixel image and the actual SDL framebuffer. Finishing on the first tap
suppressed the second; out-of-screen/noninteger inputs generated no output.
The original scene and callback body are in the editable source.
