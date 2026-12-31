# BQ: from a real raylib Android game to a bounded guest window contract
BP imported an unchanged open-source raylib Classics Snake Android build but failed before drawing on
ANativeActivity_setWindowFlags(activity,0x400,0). BQ adds the genuine NDK entry in the shared
Rust dispatcher and maintained small-Rust-CPU activity driver. The guest fullscreen flag is confined
to its virtual app-content window: ARMR has no Android status bar to hide and never changes the user's
desktop, power, capture, or security policy. Unsupported flags return an explicit compatibility error.
The add-mask takes precedence for bits present in both arguments (AOSP native/android/native_activity.cpp
forwards values=add, mask=add|remove). Lifetime checks reject retired, interior and unrelated activity
pointers. The independently checked Rust regression exercises set, clear, overlap, atomic rejection,
new-Activity reset, and stale handles. Strict Clippy passed for the three touched Rust crates.

**Actual CLI route:** built the stock raylib 5.5 Android backend + stock NDK r27d glue + original
upstream snake.c (exact source hashes and licenses in examples/raylib_snake). Imported the resulting
ARM64 APK into a fresh library and ran it with the local Linux native host, Mesa llvmpipe offscreen.
Raylib initialized real GLES programs, textures and its 224-glyph font. Over 120 game frames were
presented. Frame 5's real 1280x720 image contained the four upstream colors RAYWHITE, LIGHTGRAY,
DARKBLUE (snake), and SKYBLUE (fruit). Frame 95 with no input had the head at top-left (602,278).
In a second trial, a private test host fed SDL a Down-arrow press/release. The same guest received both
Android key events and its head moved to (386,495) by frame 95. The capture is an actual game
frame; not a mock screenshot. Not physical keyboard/hardware, sustained FPS or commercial-game proof.

**Remaining failure:** the configured four-second stop sends native focus/window/stop/destroy; stock
NDK glue logs APP_CMD_DESTROY, but its destruction callback does not return before the host's deadline.
The CLI returns code 8, not a false success. This is not advertised as a cleanly playable release.
No change to the APK to hide it; no Linux hardware or Windows gameplay claim. Regenerate or examine
the fixture with examples/raylib_snake/build.py. No package outside the private workspace was modified.

## BR: verified terminal session shutdown (supersedes BQ's timed-exit failure)
The Android game was unchanged. The packaged APK was independently hashed in the BQ, BR, BT, and BY archives: SHA256 0fcf0fce27f36498e44ce0c3aff733bfe2d70f301d5b4a9905a23073ba946426. Its native worker receives APP_CMD_DESTROY, sets its close flag, but
polls indefinitely once more after losing focus. Unbounded waiting is appropriate
for a running/paused activity, not for a terminal host whose window, input queue
and ordinary event producers are already gone. For final shutdown only, Rust
captures the exact worker's looper token while its real Activity queue is attached.
After Stop, final Destroy begins: queued work is delivered first, and a genuinely
idle unshared command-pipe-only looper may be retired only after a real final
command was delivered, a 350ms grace and an indefinite poll with no work ready.
The caller receives POLL_ERROR from that closed looper; no input, timeout, destroy
acknowledgment or successful return is invented. Acquired/shared, extra-descriptor,
queued input/frame work, choreographer, normal background waits and Activity
recreation remain outside this narrow terminal policy. An app that does not run
its callbacks and stop its threads still fails.

The unchanged game then really executes cleanup after EGL has been unbound. Android's
release libGLES has an explicit no-current-context dispatch table
(https://android.googlesource.com/platform/frameworks/native/+/master/opengl/libs/EGL/egl.cpp).
For the supported void cleanup/binding operations, ARMR makes no driver call and
doesn't access guest pointers or mutate another context's resources after a successful
explicit unbind on that thread. Rebinding re-enables normal validated behavior.
Queries/drawing and unknown entrypoints were not turned into success stubs.
The real EGL guest created a texture, released its context, called glDeleteTextures,
rebound, observed the same texture live, then deleted it for real and proved it gone.

**Observed Linux (offscreen llvmpipe):** fresh CLI import → run --wait: 221 actual
frames, upstream “Window closed successfully”, NDK android_app_destroy, worker ok,
native shutdown pass, exit 0, subsequent list Ready. Separate instrumented SDL
Down-arrow followed by an actual queued window-close (not a timer): 148 frames,
exit=closed, genuine cleanup and process exit 0. A different unmodified NDK glue
application completed a real save/destroy/recreate with 24 saved bytes and 172
worker frames, without treating recreation as process termination. No synthetic
keyboard fixture is linked into the distributed host. Hardware, commercial APKs,
native Windows runtime, GMS and broad Android conformance remain unverified.

## BT — the host window gets the guest's frames
Before BT a Linux native-activity worker swapped its own EGL pbuffer rather
than updating the SDL output surface. A screenshot of that guest surface was
not evidence of display presentation. The independent raylib Snake also asked
Android for an 800×450 window backbuffer; the old bridge always gave its EGL
surface the 1280×720 host extent. The game therefore drew into a corner.

The Linux worker path now creates the guest window pbuffer at its requested
size, stores the most recent frame in one private GPU texture and lets the SDL
owner scale and swap it onto the actual host target. The compositor uses an
unshared EGL context, restores both threads' actual bindings, and doesn't
alter the guest's program, buffers or texture state. Cross-context ownership
uses driver-advertised GPU fences and waits where available, otherwise a
synchronous completion. Superseded frames may be dropped; normal compositing
does not read pixels back to the CPU. Windows GDI and ordinary owner-rendered
native apps retain their prior path. Changing geometry on an *already created*
EGL surface and physical desktop/device performance are not claimed.

Local software-EGL evidence (same unmodified upstream APK):
- An independent hook counting successful underlying EGL swaps on the real
  surfaces saw BS: 227 child swaps, **0** host-target swaps. BT: 210 child
  swaps and **206** host-target swaps. Counts vary with time. These runs do
  not compare equivalent presentation workloads and are not an FPS benchmark.
- Comparing the exact same first frame showed that the 800×450 guest image,
  nearest-neighbor enlarged, matched **all 921,600 pixels** in a separate
  1280×720 owner-target readback before its swap. Correct orientation, grid,
  snake and food; multiple independent game runs closed normally, status Ready.
- Lantern Harbor used the same compositor and still completed an actual
  destroy/recreate with 24 saved bytes. Signal Garden's owner-only path
  was unchanged. Rebuilt Windows package is not Windows runtime evidence.
- The Linux test uses SDL offscreen + Mesa software rendering. A normal
  local X11 test session was also attempted, but the environment denied
  creation of the X server's listening sockets. A physical/visible Linux
  desktop, native Windows, commercial gameplay and hardware timing remain open.

The packaged Run-Raylib-Snake.sh --headless captures **the host target** in
demo-output/raylib-snake.bmp. Developers can request independent raw guest
and host-target evidence using ISOMR_PRESENT_CAPTURE_BMP / INDEX and
ARMR_WINDOW_CAPTURE_BMP / INDEX respectively.

### Windows candidate

After the normal dependency preparation, use `Run-Raylib-Snake.cmd` or
`Run-Raylib-Snake.cmd --quick`. This carries the identical Android game and
pinned notices checked in the Linux handoff. It does not contain saved game
data, a downloaded Windows binary of Snake, or a screenshot passed off as a
running guest. The native Windows launcher/game still requires real Windows
validation. No hardware performance result is inferred.
