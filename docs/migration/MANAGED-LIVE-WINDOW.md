# A live host window for a managed Android View

CU adds an optional input loop to the existing Rust DEX Activity route. CT
could run a fixed sequence and preview its last frame. With **--interact**, a
single resumed Activity owns its tree for the lifetime of the presenter:
a normal left-button click calls the registered app listener, and the window
displays the resulting pixels before waiting for the next click. The helper
receives only fixed-size RGB frames; it does not execute Android code.

    ./Try-Managed-APK.sh prepare examples/managed_lantern/touchboard.apk "./Tap board"
    ./Try-Managed-APK.sh run --trusted-owned-apk "./Tap board" --interact

Click the red overlapping tile twice, then the small blue tile at top-left.
The first click changes the top tile and clears its own listener; the next
activates the tile behind it. On Windows the analogous PowerShell option is
**-Interact**. The CLI and GDI viewer were cross-built, not executed on Windows.
The old --show-view still previews a finished snapshot. It cannot be combined
with --interact or interpreted as proof of interaction.

For an explicitly automated rehearsal, repeated --tap X Y posts paired
mouse-button events to this presenter's own desktop event queue. There is
no desktop automation of other programs and no listening on a network socket.
Coordinates in replay are logical 640x360. Real window events use the current
client dimensions. Button press and release must both land in bounds and within
five logical pixels per axis of one another. Focus loss cancels a press.
This is single-pointer click support, not general MotionEvent streaming, gesture
recognition, dragging, keyboard accessibility, animation clocks, or full Android
UI semantics. A launch is bounded to 128 clicks and the interpreter's instruction
limit. Window close initiates Activity shutdown; if the app calls finish,
the presenter exits without requiring a subsequent click.

**Verified on Linux, SDL offscreen.** The unchanged CT touchboard APK received
three SDL button pairs in one launch. Its own Java log reported top, back,
leaf in sequence. Four 640x360 frames were individually checked using the
actual presenter's pixel readback; independent color samples changed from top
943953 to ebbc40, underneath 2b5544 to 4a9cae, and leaf 4653a0 to 75562d.
Closing the separate foreground Android app delivered pause, stop and destroy;
a touchboard-initiated finish exited both processes without a timer. This used
local event rehearsal, not a human with a physical pointing device or a visible
desktop. The source includes the reproducible check in tests/game/qa/.
