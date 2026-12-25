# Native window for the owned EGL fixture (optional)

This is an **opt-in** host-shell experiment, not the main app or a generic APK runner. It only accepts the ABI test's known, validated, privately staged unsigned package. The original guest creates its EGL scene and runs its own Android activity, touch and rendering callbacks. There is no desktop capture, global keyboard or mouse hook, synthetic replacement image, automatic graphics download, or headless fallback mislabeled as a real window.

The bounded native shim translates OS events only. Rust owns the guest lifecycle, pause/close and content. Linux X11/XWayland obtains an X visual matching the actual RGBA8 EGL configuration. Direct presentation is confined to that window. A native Wayland-only compositor **without XWayland is not supported by this shell**. On Windows, ANGLE stays on a separate hidden CS_OWNDC render window; the existing GDI fallback presents the guest framebuffer in the visible client. Direct HWND swap is intentionally not promoted.

1. Prepare the private original EGL fixture stage as described in [the activity instructions](../activity/README.md). Keep trusted native dependencies separate from guest files.
2. Linux: install development headers via your distribution (Xlib + EGL/GLES); point `ARMR_JIT_LIB` to the pinned Dynarmic adapter; `./native/angle-ffi/desktop/build-linux.sh /tmp/armr-window` from the repo root. This only compiles. In a **real graphical desktop session**, with the pinned native library on its trusted loader path, run:

       /tmp/armr-window/cargo/release/desktop /path/to/private-stage

   For a bounded smoke run, add `--timeout-seconds 30`; close the window before then for a normal exit. Expiry is cancellation, not visual acceptance or permission to run more guest code. No `DISPLAY` or suitable native visual is a failure, not a pass.
3. Windows (source/compile-level checks only): requires the portable staged-fixture SHA-256 reader (migration component commit `a58d293` or its integrated equivalent), not the old Linux-only staging reader. Use an x64 VS developer PowerShell, Rust MSVC target, CMake, matching trusted pinned ANGLE headers/import libraries and Dynarmic import library/DLL. Run `build-windows.ps1` with `-OutputDirectory`, `-AngleInclude`, `-EglImportLibrary`, `-GlesImportLibrary`, and `-DynarmicImportDirectory`. Launch `cargo/release/desktop.exe` within that output with the private fixture stage as its sole positional argument. Supply the matching runtime DLLs beside the program or via a trusted loader location. No installer or Windows runtime execution is claimed here.

Expected **manual** check: see blue field and asymmetric yellow top-left/purple bottom-right markers; click-release changes center to orange, release again to blue. Resize, minimize/restore, focus away/return and close with title bar or Escape. Review actual colors/orientation/clicks before reporting success. Native swap count is not a visible correctness result, hardware GPU proof or game-performance measure. The separate Mesa pbuffer test is not a window acceptance test.

A healthy close dispatches orderly activity events and then exactly one process-finalization call. Failure or deadline shuts down without additional guest callbacks. This uses the migration driver process-lifecycle update (`aed9da3` or its integrated equivalent).

The dedicated, focused client accepts letters, digits, space, arrows, Enter,
Backspace and Delete as NDK key transitions (Windows VK or X11 unmodified
keysym mapping). Escape remains a local close shortcut; no global capture,
composition, typed text, keyboard modifiers or IME is supplied. Key delivery
uses the same guest queue and callback safe point as motion. Minimize/focus
loss drops unobserved input; at healthy guest-requested finish, the shell
drains the pending request after returning from the guest and does not dispatch
duplicate teardown. Deadline/fault still cancels without any extra guest calls.
Physical input and visible display remain unverified in the restricted cloud.
