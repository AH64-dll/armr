# Guest GL fence ownership (AJ)

All six standard GLES sync calls now use bounded Rust virtual identities.
A guest sees only monotonic tokens; the native driver handle is retained
privately through the shared-context registry. No guessed pointer fallback.
IsSync on an unknown token is false, deletion of zero is a no-op, and
other stale/unknown handles produce the typed GL error (client wait returns
WAIT_FAILED). Successful actual driver deletion retires the token, which
never acquires the identity of a later native fence. Remaining actual fences
are explicitly retired at orderly native shutdown before destroying the
driver context. A serialized native boundary protects the shared registry
while a driver call uses the handle. Actual supported contexts/driver
procedures gate the six entrypoints; ES2 does not advertise core sync APIs.

The driver decides real fence condition, status, timeouts, flags and
synchronization. No fake signaled status. Exact GL query pnames have one
scalar result even when the specified capacity is large. Guest destinations
are checked before publication, and only actual output length/value is
written. Independently observed Mesa returns reported length 1 with capacity
0 while leaving the output value untouched; preserve that actual reported
length but never write a value at zero capacity. No guarantee of a bounded
wall-clock return from a native graphics driver on a lost/hung device.

Exact same original APK on the previous AI host creates/deletes 24 valid
fences, observing 114 equal numeric pairs among generations (no raw pointer
values logged, no guessed/stale calls attempted on that host), rc8 after
the generation check fails. AJ sees 24 distinct opaque tokens and no equal
pairs, actual protected-page scalar query, empty query length1/sentinel
preserved, and stale/guessed tokens refused. A real shared EGL worker
renders a texture, creates/flushed actual fence, then an owner context
waits with actual client/server fence operations, confirms signaled status
and reads RGBA(64,191,128,255). Owner deletes the fence, worker observes
retirement, releases EGL and exits. Native293/mixed299, actual GLES2 272
with six core names not advertised. Actual local Mesa software rendering,
not physical GPU, commercial title, actual Windows or EGL fence-extension
implementation.
