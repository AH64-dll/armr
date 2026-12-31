# Lantern Harbor

Original ARM64 native-only Android sample. The installed Android NDK's
unmodified `android_native_app_glue.c` supplies the ANativeActivity entry,
command pipe, worker pthread, lifecycle/input dispatch and teardown. Our
source supplies only `android_main`, a small interactive harbor scene and
actual worker EGL context/window creation, draw/swap and resource retirement.
Click or drag a lantern, or use Left/Right; the gold marker indicates the
selected lane. The app saves its selection in its private data directory.
Left/Right also changes a small mint-colored Activity-local marker that is
not stored in that file. Escape asks Android to finish the Activity using
the actual NDK `ANativeActivity_finish` API, while the worker continues
processing lifecycle commands until real teardown.
It has no DEX, Lua, network, external assets or accounts.

Build with an installed x86-64 Android NDK (r27d was used for development):

```sh
export ANDROID_NDK_HOME=/path/to/ndk
python3 examples/lantern_harbor/build.py
```

The build consumes, but does not redistribute the installed NDK sources,
header, toolchain, or SDK. The upstream native app glue is AOSP copyright
2010, licensed Apache License 2.0, and the compiled APK carries the
installed upstream NOTICE in `META-INF/android-native-app-glue-NOTICE.txt`.
The full license is also included in the APK at
`META-INF/LICENSE-APACHE-2.0.txt` and in this source directory.

The ordinary unsigned local APK can be imported with ARMR under the
sample profile. Set ARMR_HOME to the absolute sample directory and
ARMR_BUILD_DIR to the native ARMR build:

```sh
armr import lantern_harbor examples/lantern_harbor/build/lantern_harbor.apk
armr run lantern_harbor --wait
```

The profile selects `native_activity_presentation = worker` so that the
host pumps real lifecycle/input events without issuing competing owner-thread
swaps. The scene requires actual worker looper/pipe, input and EGL behavior
from the runtime. It must not be reported working solely from a successful build:
the worker has to render, handle a real host input event and return through
the native glue lifecycle. The profile's three-second render limit is for
local bounded observation, extend it for regular interaction. A private
trusted local profile may opt into `native_activity_recreate_once = true`
to exercise the actual save/destroy/recreate callback path once; it is
not enabled in the default shipped profile. The sample gives the official
glue a versioned, malloc-owned 24-byte saved state and reads the genuine
glue-owned restored copy at the next android_main, before Resume. The
visible mint marker persists through that saved-instance exchange but
not through a normal file-only reopen.

## Observed local O integration

The original ARM64 ELF (SHA-256
`000c13739beb26ce59dbf59d506feebb723ee49e7d92c9d016965bf5b5c0ae17`) was built with
unmodified NDK r27d glue source
`36b26c94ae8a580d3550dfd3e320c1ebf304023fdcec4fe38336d06b2736b5b7`.
The prior N runtime imported it but failed inside the real glue worker at
missing `AConfiguration_new` and left the owner waiting on the glue condition
until the external observation timeout. No frame or save was produced.

The same imported APK then ran on integrated O-worker-first host
`eeaca354a94300b5fc7daee447130a42e4f0fadd`, host SHA-256
`13e4183fce751300c9929f37c26b3ad16464b9a5fff0d10343cd7d4d27277f7c`.
Actual software Mesa/EGL pbuffer, 1280×720, no visible desktop:

- Clean visit 1: official glue prepared its real worker looper; the default
  qualifier logs were all neutral, and the bounded extra configuration copy
  passed. Worker tid 2 opened EGL, swapped 71 frames, retired EGL, and returned
  through official APP_CMD_DESTROY. Lane 2 initially selected, zero inputs.
- Visit 2: a private local observation helper enqueued actual SDL mouse
  down/move/up and Right-key down/up on the host window. The production
  queue and unchanged official NDK glue delivered all five to worker tid 2.
  Lane 2→3→4, one tap and one key press, 129 actual swaps, saved (2,4).
- Reopen visit 3 without injected input: lane 4 restored, 153 worker swaps,
  saved (3,4). At (640,660) and (1152,660) the actual BMPs changed from
  gold/dark `(247,197,94)/(13,37,58)` to dark/gold and the latter survived
  reopen. All sampled 1280×720 images had 19 distinct RGB colors; the
  skyline and five lanterns were visibly rendered.
- Visit 4: a real SDL close event during a pointer down delivered Android
  motion CANCEL=3 on worker tid 2, restored lane 4, zero taps/keys, three
  swaps, saved (4,4), exited via the actual close lifecycle.

All four O runs exited 0, reported worker presentation and successful native
shutdown, and returned launcher state Ready. The observer only enqueued real
host SDL events; it did not invoke any Android callback, inject a guest
result, or supply image pixels. It is not part of the app/runtime product.
Software EGL and these owned-application observations do not establish
physical input, visible-desktop rendering, Windows, commercial games, or FPS
gains.

## Observed local P saved-instance recreation and finish

P's original sample ELF SHA-256 was
`b6b94b79b393596d576b7df1b94c11739e63accd8c3972986b029228fb7403b1`,
compiled with the same unmodified official NDK r27d glue. The first P
lifecycle host program `565a0b2` (host SHA-256
`e1fbe66c2d7b2fe20c08aa90387a640b7370a565277dffd83c5aac7641c445b7`)
was exercised through the real package importer and launcher, using actual
software Mesa pbuffer rendering and the host SDL input queue.

- With the copied profile explicitly set to recreate once, actual mouse
  drag and Right input on worker tid 2 changed lane 2 to lane 4 and the
  non-file mint marker to 1. Official `SaveInstanceState` delivered the
  real worker's malloc-owned 24-byte object: lane 4, marker 1,
  prior frames 56, check `801b4199`. The old worker retired EGL after 57
  actual swaps, received Destroy, returned through the official glue and
  exited successfully.
- A distinct Activity address and real new worker tid 3 received the
  official glue's saved-instance copy, logged the exact same 24 bytes'
  fields and check, then rendered the restored marker. The worker retired
  its EGL context after another 52 actual swaps. The actual last captured
  present was number 100 (after the first worker's 57 swaps); the
  1280×720 frame's mint pixel (969,63) was RGB(114,230,198) and the
  selected-lane gold pixel (1152,660) was RGB(247,197,94). Host result:
  109 swaps, recreated=1, saved_bytes=24, successful normal shutdown.
- Disabling recreation **only in the copied profile** and reopening the
  same imported app restored the persisted lane 4 but logged
  `source=file marker=0`. The mint pixel became background RGB(11,24,38)
  while the gold pixel remained. 136 real swaps and no saved-instance
  callback. This control distinguishes actual restored bytes from a
  coincidentally retained disk value.
- A fresh ordinary-profile run received real SDL Escape down/up.
  The actual worker called `ANativeActivity_finish(app->activity)`,
  continued processing the official commands, retired its EGL context
  after 25 swaps, and returned. The host ended with `exit=finished`,
  recreated=0, saved_bytes=0, success and normal shutdown (936 ms elapsed
  versus the profile's three-second timeout).

All three P runs ended exit 0 and Launcher Ready. The official glue was
unmodified, the local observer merely queued actual SDL events, and captured
frames were visually inspected. This is a bounded opt-in local recreation
of a real Activity lifetime, not Android OS process death/relaunch, broad
framework compatibility, physical-input/desktop/GPU evidence or FPS
measurement. No private observer is part of the distributed app.

## Q focus and visibility

Left/Right commits on an ordinary matching key release. Actual focus loss
ends a captured drag and canceled held keys do not commit a selection.
The original worker app uses the actual focus and Pause/Resume callbacks.
Minimize retains the existing surface; restore resumes without invented
focus. See [Q actual host lifecycle observations](../../docs/migration/NATIVE-ACTIVITY-WINDOW-STATE.md).

### Frame clock (W)

A second genuine guest-created pthread coordinates the animation through
process-local eventfds. The frame clock blocks on a real poll of its control
descriptor when inactive, and uses ppoll's 16 ms wait while active. Its
duplicated writer increments the frame notification counter; the stock
NDK glue worker receives the actual ALooper user identifier, descriptor,
and pointer, drains the count, and renders only while active. Startup
uses a blocking eventfd handshake between the two actual workers. They
join and retire their own descriptors before the glue's final teardown.
There is no host-injected frame or fabricated event; no FPS or physical
display claim is made. Eventfd and poll remain a bounded, explicit
compatibility subset; see the runtime migration receipt.

### Kernel-style timer readiness (X)

The actual frame-clock pthread now owns a MONOTONIC timerfd and an epoll
interest list watching both the control eventfd and the timer. It blocks
until a real control/expiration, disarms on focus loss or pause, and
reads the actual elapsed periodic expiration count (multiple expirations
may accumulate). The separate NDK glue worker receives that count on
its already-owned frame eventfd and renders. The app confirms actual
opaque epoll data/flags, timer arm interval and explicit disarm, deletes
both watches and closes its timer/epoll descriptors before joining.
The original W diagnostic still exercises direct eventfd/poll. No
arbitrary kernel emulation, edge triggering, socket or hardware claim.

Y additionally uses ordinary Bionic syscall(SYS_timerfd_create, ...)
and syscall(SYS_epoll_pwait, ...) in the real frame-clock worker,
alongside the named NDK functions; all resolve to the same owned guest
descriptors. The original diagnostic also executes real AArch64 SVC
for the modeled standard operations and demonstrates negative kernel
error values without changing guest errno, versus libc's -1/errno.
No unmodeled kernel operation is forwarded to the host.
