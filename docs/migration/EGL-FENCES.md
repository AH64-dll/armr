# Actual EGL KHR fence synchronization (AK)

The EGL 1.4 guest advertises EGL_KHR_fence_sync only when the actual
initialized display advertises that extension and all four real native
procedures exist. EGL_KHR_wait_sync additionally requires the native
extension and real wait procedure. Driver extension/procedure support
is checked once on the retained actual display. Missing support yields
no advertised extension or resolved guest procedure. This is fence-only,
not reusable sync, OpenCL events, native Android fence FD import/export,
other extensions, or EGL 1.5 core coverage.

Rust's existing display/config/context/surface virtual namespace now also
owns up to 256 live EGL fence objects, monotonically tagged and bound to the
validated display. Native identity only crosses the private driver ABI, never
guest registers. Empty fence attribute list is bounded; unsupported type or
attributes are rejected. Actual driver controls fence status, error,
client/server waits and timeout. Query output is a single checked EGLint,
not a raw pointer. Stale or wrong-kind identities cannot authorize the
native fence. Logical guest terminate refuses while guest-created contexts,
surfaces or fences remain. Remaining live actual fences retire before
orderly host display destruction. Native driver stalls are not promised
to have a bounded return on lost hardware.

Independent actual Mesa EGL1.5 display advertises both KHR extensions and
all five real functions. The same authored diagnostic APK on AJ reports
advertised0/wait0/complete0, honest prior absence (not a crash). AK actually
advertises both, creates/destroys 16 distinct virtual fences, checks exact
protected-page scalar query, rejects invalid attributes/type, refuses
logical terminate with a live fence, refuses stale/wrong-kind references.
An actual separate GLES2 worker renders a shared texture and creates/flushed
native EGL fence; owner actual client/server waits, query signaled and
reads RGBA(191,64,128,255). Owner retires; worker confirms stale refusal
and EGL release. Normal actual GLES3.2 native300/mixed306 and forced actual
GLES2 native279 both produce the identical synchronized pixel. Core GLES3
GLsync remains unavailable on actual GLES2; EGL extension is distinct.
Cumulative native ELF rc0/import1241, no physical GPU, Windows execution,
commercial compatibility or generalized managed Android claim.
