# Actual shared guest GPU buffer names and storage (AC)

The Rust gfx_buffers module owns a bounded shared guest name registry and
the upload staging used by ten common buffer commands:
Gen/Delete/Is/BindBuffer, BufferData/SubData/Storage, CopyBufferSubData and
BindBufferBase/Range. Native GL determines actual realization, current
context binding, storage, immutable constraints and deferred object
references. Generated-but-not-realized names are not fabricated buffers.
Explicit unrecognized/stale guest names cannot identify a host private
buffer; unknown deletion is ignored. Actual native EGL teardown releases
the driver objects and retires the Rust registry/map leases.

Up to 65,536 live guest names with bounded generation and guest output
preflight; no unbounded C++ vector indexed by guest count. Actual GL
buffer size and Rust map leases govern subdata/copy ranges. Invalid scalar
arguments return ordinary guest GL errors before attempting guest reads.
Valid positive subdata with an invalid address fails closed rather than
passing a host null or foreign pointer. Actual driver calls see only
exact owned staging, or a true NULL for GPU allocation/orphaning. In
particular BufferData(NULL) no longer zero-fills a temporary CPU vector
the size of the requested GPU buffer. Nonempty uploads reserve then read
exact guest bytes, avoiding a separate zero-fill pass. This is a known
allocation/copy mechanism, **not** a measured game FPS gain. Existing
64 MiB data / 256 MiB storage staging limits retained.

Both the compatibility glBufferStorage name and newly explicit
glBufferStorageEXT alias require the actual active driver's real
GL_EXT_buffer_storage extension and callable. No mutable BufferData
fallback on an unsupported immutable-storage request. Copy and indexed
buffer binding require actual GLES3 core. Older active profiles don't
advertise unsupported names, and registered invocation refuses with an
ordinary guest GL error. No new dependency or generalized buffer/GL
conformance claim.

## Actual original owned ARM64 game

Same rebuilt NDK app on immutable AB reached the real framebuffer
checks, then stopped with rc8 at an ordinary negative BufferData size.
AC returns GL_INVALID_VALUE before dereferencing the invalid pointer,
valid generated name realizes only on real bind, a guessed/stale name
cannot replace that actual binding, unknown deletion safe. Real null
orphan and byte upload, actual buffer copy and map readback, actual UBO
index/base/range query, immutable EXT flag and exact data readback after
allowed subdata mutation; mutable reallocation refused. Four actual
owned-game markers pass, native246/mixed252. With the genuine Mesa
extension disabled via MESA_EXTENSION_OVERRIDE, both storage entry
lookups unavailable and 246 checks pass without fabricated success.
Actual software GLES2 240 passes base names/storage, explicit indexed
core/extension refusal and native shutdown. Actual Mesa software only.
