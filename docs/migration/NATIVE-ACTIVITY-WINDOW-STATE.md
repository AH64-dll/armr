# Q: real owner-window state, canceled input and retained-surface pause

The native Activity route now opts into a bounded stream of actual owner
window events. It merges pointer/key/window-state fronts by a strictly
ordered monotonic enqueue stamp. Pointer capture cancellation comes before
loss or minimization. Rust ends only accepted held keys using reserved
release slots, genuine AKeyEvent ACTION_UP with FLAG_CANCELED (0x20), the
original downTime and no invented press. The old active app has an actual
opportunity to consume input before lifecycle delivery: the worker drains
bounded real pending/issued handles; an owner-driven app receives its real
registered redraw callback if necessary. A remaining count is reported,
not asserted completed. Inactive input and stale autorepeat without a new
accepted down are refused. Lua profiles do not opt in or accumulate state
events.

The actual native Activity owner's Rust flags distinguish:
- focus loss/gain while visible: onWindowFocusChanged(false/true), no Pause;
- actual minimize: effective focus false, then onPause, retaining the
  existing EGL surface and input queue;
- actual restore: onResume, then effective focus true only when the host
  reports focused. Focus gain while minimized never resumes.
- owner redraw/present is suspended until resumed and effectively focused.
  Worker apps decide rendering from their real callbacks; the host does not
  forge worker rendering or swap counters. A timed recreation waits for
  actual visible focus and the original run deadline still bounds it.

Startup maintains the existing logical-active Activity contract; it is not
an assertion that a physical desktop or SDL offscreen surface has gained
physical focus. This is a bounded desktop lifecycle mapping, not Android
OS background/surface-destruction conformance. No general Java/ART
execution, arbitrary input/IME/device support or multi-window privilege.
Windows shell WM_SIZE forwards actual size-state messages to its display
child on the same owner thread; it only queues the event, never invokes a
guest callback. Linux uses SDL window events. The Windows source and Rust
checks are not native Windows gameplay.

## Actual development observations

Final exact release host SHA256
`13108843db4ba897cd63a33acad1e987bceb178f95feb9b6f7c7c3d5b95f81e0`.
Original Lantern Harbor updated ARM64 guest uses installed, unmodified
official NDK r27d native_app_glue SHA256
`36b26c94ae8a580d3550dfd3e320c1ebf304023fdcec4fe38336d06b2736b5b7`.
A private local observer queued actual SDL input and window events in the
production queue, not guest callbacks. Same product-owned guest previously
run on exact P host received no intermediate focus/pause commands,
committed inactive inputs and ended lane1, taps1, keys4, no canceled key,
166 actual worker swaps. On Q, actual tid2 focus loss and gain both
frame21; pointer CANCEL restored lane3, actual canceled Left release
flags32, inactive and stale repeat refused. Minimize focus loss/Pause
both frame35; actual focus gain while minimized reported old0/new0,
no effective focus or resume. Restore Resume and focus gain both frame35.
Two intentional Right releases ended lane4, marker2, taps0 keys2 motions3
canceled_keys1, resumes2/pauses2, gains3/losses3, 102 actual worker swaps
and orderly shutdown/Ready. Actual 1280x720 visual observation:
right gold pixel (1152,660) RGB(247,197,94), mint (969,63)
RGB(114,230,198); capture SHA256
`afce2cb5aa293f180fcade9b7527f27422787c42597e23dca6eb24fcedc6ed4e`.
Two mint markers distinguish two intended releases. Actual state file (1,4).

Owner-driven Signal Garden (actual AAPT2-linked binary resources) received
the same real ordered events and canceled key flag, focus loss/gain
frame9, Pause/Resume frame24, gain while minimized old0/new0. No owner
present while inactive; old input-drain callback adds one guest-rendered
frame without presentation (guest90, 89 host presents). Final actual
selected stem4, taps0 keys2 canceled_keys1, resumes2/pauses2 and
gains3/losses3. Real selected marker pixel (760,653) RGB(244,190,103),
capture SHA256
`b28e3b3a10713e3932a640842e5e6b95afab906c34ddd2c15f2cc4df1e7998c2`.
Both original app images visually inspected, actual private saves and
native shutdown verified. The private SDL observation helper is not part
of the runtime or distributed package. No physical input/desktop/GPU/FPS
claim. An ordinary clean original app launch sends no automated input.

Windows source-only additional verification: genuine Debian-packaged GCC
14-posix MinGW x64 syntax-checked both changed Win32 game shell and full
native_gles.cpp. The latter used exact public ANGLE headers from official
ANGLE commit `2dce3ad75ffe7a6d989f9f14b92fdf083e11febd` (manifest of seven
downloaded header digests SHA256
`2736645398ca23b4751be92eae3fda2962d3a3e3eda1eda0447c29f89147c448`).
No dummy APIs, Windows import libraries, linking, driver or Windows
runtime result; full actual Windows host remains a distinct gate.
