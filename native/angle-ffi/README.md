# A5 native presentation seam

This C library adapts a **borrowed, already-current** GLES/EGL context to
`armr-gfx`. The runtime retains ownership of the EGL display, context and surface.
On Windows this seam is intended to link to the same pinned ANGLE libraries used
by the reference runtime, not a downloaded replacement driver. No search path or
automatic library install is added. On Linux use the host's EGL/GLES development
libraries. Never expose the view or a native window handle to a guest.

- Build this folder with CMake, with the ANGLE prefix first in
  `CMAKE_PREFIX_PATH` on Windows. Pass the linked `armr_angle_get_api_v1()` table
  to `armr_gfx::CurrentSurface::capture` on the owner thread. Keep the context
  and loaded API alive for this borrow. A changed context or non-matching
  read/draw surface explicitly fails; no implicit context switch.
- On Windows, when the shell already has a live visible display child, pass a
  `WindowBlit` for that HWND and `default_windows_path()`. The Rust fallback uses
  the actual guest framebuffer, reacquires a clipped GDI DC per blit, fits the
  client rectangle and retains bottom-up orientation. Do **not** substitute the
  direct path without a measured visible output. It is not the default.
- `Presenter` reuses one bounded scratch buffer for both the sampled color
  metrics and RGB→BGR conversion. A swap, a nonzero probe, and a visibly
  interactive guest are three different claims.
- The C adapter refuses noncanonical GL pack state rather than mutating a guest
  context or trusting unsafe row/offset parameters. Read at a safe host GL
  command boundary, after guest errors have been captured; `glGetError`
  consumes the driver error code. The currently ported readback is RGBA8.
  Native BGRA acceleration and arbitrary guest pack/FBO state still require
  parity work; keep the legacy host available.
- The adjacent Rust input crate ports single-pointer capture-event semantics,
  logical coordinates, focus cancellation, ordered acknowledgements and UTF-16
  key events. Two deliberate boundary corrections to the reference: cursor positions
  just outside a downscaled child floor to a negative coordinate rather than
  becoming edge taps; a saturated queue reserves a slot for releasing an
  accepted pointer capture. The Rust audio crate is a timed **silent sink** only. Its owner
  must validate readable guest buffers, use monotonic time, dispatch completion
  off the UI thread, then call `dispatch_complete` when that callback returns.

## Reproduce the native synthetic check on Linux

With rustc, a C compiler, EGL/GLES development headers and libraries:

    native/angle-ffi/fixtures/run-linux.sh

Use `EGL_PLATFORM=surfaceless` for an offscreen Mesa run (the script default).
One actual pbuffer is rendered with a lower red and an upper blue row. Its GL
pixels cross the C/Rust ABI. The fixture checks color, scanline orientation,
probing, swap, unsafe pack state, size mismatch and unbound context rejection.
No video, game, host screenshots, or user data are supplied. Hardware/headless
backend limitations must be reported. This fixture does not prove visible EGL
presentation, D3D11, a playable app, or sound. Runtime integration, surface
creation and full guest GLES dispatch are **not complete** in this checkpoint.
