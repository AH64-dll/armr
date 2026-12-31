# Live EGL configuration and worker pbuffer contract
The new Rust live contract handles bounded key/value attribute lists (up
to 32 guest pairs, exact EGL_NONE key terminator, last duplicate wins),
checked little-endian four-byte outputs, one selected config result and
its pointer-width output, projected GLES2+ window/pbuffer bits and
per-actual-thread sticky EGL errors. Driver selection really calls
eglChooseConfig with the staged attributes and verifies that the native
selected config is among its results; minimum-size, exact and other
driver config matching are not replaced by guessed success. A valid
nonmatch returns EGL_TRUE and zero matches, preserving the config
canary; a zero-capacity output returns zero. The host-selected config has
real pbuffer support. In this GLES2+ compatibility layer omitted
renderable type defaults to GLES2; virtual EGL_WINDOW_BIT maps to the
fixed host window backing pbuffer. Unsupported native pixmap/API bits
are not advertised. There is only one exposed selected config.

EGL initialize/query version are consistent, capped at the guest 1.4
subset (not EGL conformance); the layer identifies itself as ARMR,
OpenGL_ES only, and advertises no unimplemented EGL fence extensions.
eglQueryAPI is a real native driver query. Explicit unsupported context
versions/attributes cannot silently become an ES2 success; actual
context attribute query uses the native driver. All live guest contexts
still share the host GPU resource group; independent EGL namespaces
and full extension/lifecycle coverage are not claimed.

Window surfaces route to the fixed-size host-backed virtual surface.
Auxiliary pbuffers have the actual requested width/height, bounded
0..4096; actual driver limits still apply. Rust owns a bounded map of
native-confirmed created surfaces. Unknown or retired surface queries
are refused; worker viewport derives from its actual drawable, and an
auxiliary pbuffer swap goes directly to the real EGL driver instead of
the host window compositor. The existing worker-created window path
retains the real compositor. Owner context remains the host render pair;
worker requires the same draw/read surface. Unsupported owner custom
binding and split drawable binding are explicitly refused. Native EGL
handles are still used as guest tokens for the admitted objects, so
numeric native handle reuse across lifetimes is a remaining migration
issue, not a guarantee of durable virtual name identity. The next step
is a Rust virtual display/config/context/surface registry.

eglReleaseThread now actually releases the calling thread's binding
without silently destroying a caller-owned context or surface; explicit
destroy and real host shutdown retire them. Contexts have a bounded
admission limit and driver-confirmed existing identity. Guest terminate
retains the host-owned display; full guest display lifecycle is still
open. Actual driver errors are preserved per calling thread, and
unreadable guest memory remains a runtime refusal, not a pointer handed
to EGL. No ANGLE runtime or physical GPU execution asserted.

Actual native NDK authored game on the immutable AD host failed nine
of ten new checks. AE normal native264/mixed270 pass, actual forced
Mesa ES2 native258 passes. Same real worker fixture created a 23x17
pbuffer, actual queried context version 3 in ES3.2 and 2 in ES2.0,
rendered and read RGBA(64,128,191,255) on both. Subsequent explicit
destruction/refusal and isolated thread-error behavior checked. Earlier
shared sampler resource worker actual Mesa ES3.2 yielded red nearest
(255,0,0,255) and linear (191,0,64,255), and ES2 refusal passed.
Lantern Harbor's real official NDK glue worker window and actual
24-byte recreation remain working. See exact build receipts in
LOCAL-2026-12-28.md. No FPS inference from these functional checks.

## AF: virtual object identity supersedes the native-handle limitation

All guest EGL display/config/context/surface identifiers now come from a
monotonic opaque Rust namespace. Native driver pointers remain private.
Kind, owner runtime, live/deferred state and reverse identity are
validated; the same numeric native pointer can be reused by the driver
without reviving any retired guest token. Actual driver binding commits
only after its successful call. Rust tracks the real calling thread's
binding, including a current object whose destruction was requested
elsewhere. Release/unbind and actual thread exit reap retired identities
when the last binding disappears. Bounded weak TLS cleanup cannot keep a
destroyed runtime alive. Native contexts and surfaces owned by guests
but not currently bound are still retired at the real host shutdown.
Private root objects cannot be destroyed by a guest. The Rust registry
bounds display/config to one each and guest context/surface identities
to 256 each plus roots; no native pointer fallback.

The identical owned guest on previous AE actually reused 12 of 24
native numeric context/surface names, failing the two virtual namespace
checks (rc8). AF had zero repeated names across the same 24 actual driver
generations. Actual deferred deletion from a separate thread preserves
the bound worker's original current guest identity, renders a red pixel,
then releases and rejects stale handles after actual fresh allocations.
All four new checks and prior EGL/pbuffer tests pass in the final native
and mixed diagnostic and forced real ES2.0. Existing worker-created
window, recreation, shared sampler driver controls remain functional.
No new registered names. The native display is still privately retained;
complete guest display initialize/terminate lifecycle and explicit
direct owner EGL rendering are open, as are independent nonshared
resource groups and unsupported EGL extensions.

## AG: direct owner EGL and logical display generation
A typed native_activity_presentation=guest_owner profile allows an
actual owner-thread guest context/window drawable, with the same real
driver presentation path as the existing worker. The Activity's own
redraw callback swaps; the owner does not issue a duplicate host swap.
Frames are counted from actual driver presentations. The original
host-owner redraw route and worker route stay independent. On actual
Activity teardown the guest retires its own objects and logically
terminates EGL; only then does the native host restore its own retained
root context for cleanup or the next Activity. No synthetic callback
or visual substitution.

Guest display initialization is explicitly logical over the private
real host display. A valid uninitialized display reports
EGL_NOT_INITIALIZED; successful initialize admits the selected config,
terminate after actual guest object retirement expires the old config
token, and reinitialize assigns a fresh generation. The runtime refuses
termination while guest-owned contexts/surfaces (including deferred
ones) still exist, rather than claiming destruction it cannot perform.
It never terminates the private real display until native host shutdown.
Existing default owner/worker compatibility initially sees an active
logical display; the explicit guest_owner route starts uninitialized.
Independent nonshared resource groups and complete EGL extension/
termination semantics remain open.

The actual alternate Signal Garden guest APK uses its own EGL calls on
onNativeWindowCreated/RedrawNeeded/Destroyed. Immutable AF default
owner route, same exact APK, fails actual eglMakeCurrent. AG real
guest_owner mode initializes and reinitializes; old config rejected,
live-object terminate refused, owned context and surface real, then
actual release and logical termination. Normal109 swaps, real SDL
pointer/key/focus/minimize/recover179 swaps and selected stem4, reopen118
swaps persisted stem4. No extra host presentation: guest swap count
equals actual host count. Separate owner recreation actual save callback
malloc16 bytes, old90/new79 swaps, restored matching frames90/check
956c0ff0. Final actual frame shows restored green square, not file-only
state. Existing original Signal and official worker Lantern/recreation
remain working. See LOCAL-2026-12-28.md for exact artifacts and pixels.
