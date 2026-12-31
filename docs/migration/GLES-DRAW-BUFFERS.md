# Actual indexed draw-buffer state and exact framebuffer clear extents (AB)

Rust's gfx_draw_buffer module now decodes the standard 14 core calls:
draw/read buffer, four ClearBuffer forms, ColorMaski, Enablei/Disablei/
IsEnabledi, BlendEquationi/Separatei and BlendFunci/Separatei. The last
four blend symbols are newly registered. Actual driver context/profile,
procedure availability and GL_MAX_DRAW_BUFFERS are authoritative. Indexed
core state requires ES3.2; core draw/read and clear require ES3.0. Before
an actual current context the existing EGL lookup policy is retained.
With an older current profile the core procedures are hidden; direct
registered invocation gives a real guest INVALID_OPERATION, not fake
driver success. No suffixed extension alias or full GL conformance claim.

Rust reads precisely four color values, one depth or stencil scalar, or
the actual S0 depth and separate GP stencil for ClearBufferfi. Actual
draw-buffer list count is bounded by the driver and a 64-entry fixed
staging cap. Invalid enum/index/count is rejected before reading guest
memory. Native typed synchronous calls never receive guest addresses;
real driver errors enter the context's guest GL error state.

## Actual original ARM64 guest

The same NDK-built owned testgame APK on immutable AA created the real
two-color/depth-stencil framebuffer, mapped two pages, made the second
inaccessible and crashed on a **valid one-float depth clear** at the end
of the first page: old native code requested 16 bytes. Host returned 8.
AB actual guarded scalar depth/stencil inputs reached the driver: initial
real red/green pixels; combined depth=.25 or wrong stencil rejected the
same draw (blue retained), depth=.75/stencil7 accepted red. Real MRT
indexed blending and mask outputs magenta/cyan then red/magenta.
Signed color (-17,31,-80,127) and unsigned (17,31,80,255) integer clear
readback match exactly; invalid clear enum/index pointers not touched;
invalid indexed capability and draw-buffer index preserve ordinary errors.
All four new actual guest checks pass, native242/mixed248, 241 frames/two
touches, ordered shutdown. Real Mesa software EGL forced ES3.0: clear
checks pass, indexed core procedures unavailable, 239 checks; actual
ES2.0: all 14 core procedures unavailable, 236 checks/normal shutdown.
The original native four apps remain independent. No physical GPU,
Windows execution, FPS increase or commercial title claimed.
