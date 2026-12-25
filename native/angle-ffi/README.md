# A5 native presentation seam

This C library exposes the native GLES/EGL calls to `armr-gfx`. Rust can borrow
an already-current context or acquire and tear down an owned `Session` in an
exclusive per-app worker. The host keeps ownership of its display connection and
window; Rust orders EGL creation, partial-failure rollback and cleanup.
On Windows this seam is intended to link to the same pinned ANGLE libraries used
by the reference runtime, not a downloaded replacement driver. No search path or
automatic library install is added. On Linux use the host's EGL/GLES development
libraries. Never expose the view or a native window handle to a guest.

- Build this folder with CMake, with the ANGLE prefix first in
  `CMAKE_PREFIX_PATH` on Windows. Pass the linked `armr_angle_get_api_v1()` table
  to `armr_gfx::CurrentSurface::capture` on the owner thread. Keep the context
  and loaded API alive for this borrow. A changed context or non-matching
  read/draw surface explicitly fails; no implicit context switch.
- For owned sessions, pass both linked API tables and an explicit target to
  `armr_gfx::session::Session::open`. Linux accepts a surfaceless Mesa test
  pbuffer, or an existing X11 (Display, window, visual ID) or Wayland
  (wl_display, wl_egl_window) pair. Windows requires an existing HWND and
  its device context and explicitly requests ANGLE D3D11 hardware. Never use a
  display shared with another EGL owner. `current()` borrows for presentation;
  `close()` reports teardown errors. Only the Linux surfaceless route has been
  executed in this checkpoint; the host window/event-loop wiring remains open.
- On Windows, when the shell already has a live visible display child, pass a
  `WindowBlit` for that HWND and `default_windows_path()`. The Rust fallback uses
  the actual guest framebuffer, reacquires a clipped GDI DC per blit, fits the
  client rectangle and retains bottom-up orientation. Do **not** substitute the
  direct path without a measured visible output. It is not the default.
- `Presenter` reuses one bounded scratch buffer for both the sampled color
  metrics and RGB→BGR conversion. A swap, a nonzero probe, and a visibly
  interactive guest are three different claims.
- `armr_gl_get_scalar_api_v1()` with `ScalarGles` executes the 32 named
  GLES imports (viewport/scissor/clear, depth/stencil/blend/raster state, explicit flush/finish and sticky error reads)
  against the current context. Integers use low W0–W3, floats use low bits of
  V0–V3. Unimplemented imports return Unsupported, not success. The pbuffer
  fixture drives the actual two-color draw through this import adapter using
  synthetic register values; it is **not** an AArch64 or NativeActivity run.
- The baseline native `ANativeWindow_lock` and `unlockAndPost` return zero
  without providing writable pixels or posting a frame. Do not claim this
  CPU-buffer route is working. Keep it explicitly unsupported in Rust until
  it has a real implementation and acceptance test.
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
presentation, D3D11, a playable app, or sound. The fixture also checks cold restart, orderly close and an injected failure
after make-current, with recovery. Runtime wiring, window creation/input pumping
and full guest GLES dispatch are **not complete** in this checkpoint.

## Reproduce guest-driven drawing (Linux with the pinned Dynarmic build)

In addition to the EGL/GLES development files, provide GNU AArch64 assembler
and linker (`AARCH64_AS`, `AARCH64_LD` can name them) and the shared library
from the pinned, checked-in Dynarmic adapter build instructions:

    ARMR_JIT_LIB=/absolute/path/to/owned-jit-build native/angle-ffi/fixtures/run-guest-linux.sh

This independently assembles our original `scene.S` into an ARM64 shared ELF.
ARMR's Rust loader resolves its GLES/swap PLT imports to read/execute-only
trampolines. Dynarmic executes the actual guest code, including the conditional
branch, FP register arguments and return path. Two calls to the *same* loaded
guest with different phase arguments must change the bottom row (red vs green)
and leave the top row blue. The test verifies every captured pixel, actual
swaps and rejection of a bad guest surface token, which must not count as a
successful frame. The test creates only a genuine Mesa offscreen surface with
a pre-bound host context; it does not establish an Android lifecycle, APK
loader, visible window, hardware acceleration or game performance.

Set `ARMR_CHECK_EGL_LIFECYCLE=1` and provide an ARM64 C compiler
(`AARCH64_CC`, and `GUEST_CPPFLAGS` for Khronos EGL/GLES headers) to additionally
compile **the same `egl_scene.h` used by the QA NativeActivity fixture** into a
freestanding ARM64 ELF. The guest issues actual EGL init, configuration, window
surface and ES2 context creation/binding, queries, drawing, swap and teardown.
The host never passes a native pointer back to the APK. The two fixture phases
must match all 512 pixel comparisons and reject the retired surface and a
different native-window token. This is real guest rendering, not yet a packaged
NativeActivity, touch dispatch, physical display, Windows run or performance test.

The supported guest EGL subset is deliberately small: one worker thread, one
RGBA8 surface/config, one unshared ES2 context. Unbind before destroying.
Unimplemented attributes/operations fail explicitly; the selected headless
fixture backs its *virtual Android window* with a Mesa pbuffer. CPU buffer lock
returns `-ENOSYS`. Other buffer geometries are not acknowledged as applied.

The [optional NativeActivity graphics adapter](activity/README.md) connects the same guest EGL/GLES implementation to the actual ARM64 activity lifecycle and input callbacks, rather than calling a drawing entry point directly.

The [opt-in desktop host](desktop/README.md) can provide an X11/XWayland or Win32 window to the shared Rust Activity driver. It is disabled by default and requires the known owned package. Its construction/link checks must not be presented as evidence of actual displayed pixels or hardware gameplay.

[Named registration coverage](COVERAGE.md) tracks the remaining baseline symbols explicitly; [remaining parity groups](PARITY.md) describes open implementation bounds. Regenerate with `python3 native/angle-ffi/coverage.py --write` and verify with `--check`.

### Shader and VBO rendering (scoped ES2)
`armr_gl_get_draw_api_v1()` connects guest shader source, compile/link/status,
program/attribute selection, VBO upload, and non-indexed draw calls to the
current native GLES driver. Guest addresses never cross into GL: strings,
length arrays, payloads and names are checked in guest memory. Only up to eight
float attributes using registered `GL_ARRAY_BUFFER` byte offsets are supported;
client pointers are not. Uploaded U8/U16 element buffers are supported. Eligible vertex ranges are checked
against uploaded sizes before drawing. Resource names retire with each context.
Limits: 256 live objects, 8 MiB per VBO/32 MiB allocated total, up to 32 shader
strings and 64 KiB total per submission. This is not full GLES or game support. As in the rest of the opt-in runner, execute only owned fixtures.

The same `ARMR_CHECK_EGL_LIFECYCLE=1` invocation now also compiles an original
ARM64 ES2 triangle guest. It checks the guest's compiled red/green fragment
shaders and uploaded geometry against 480 interior/exterior pixels across two
contexts, excluding the raster-rule-dependent shared edge. It rejects an
out-of-range vertex fetch, unbound client pointer, and stale shader name.
It measures neither hardware performance nor displayed Windows graphics.


### Sampled RGBA8 textures (scoped ES2)
The same test now drives a real ARM64 guest textured quad too. Named 2D
textures, eight texture units, level-zero RGBA/unsigned-byte uploads and bounded
partial updates are supported; no compressed formats, framebuffer attachments
or mipmaps are implied. Rust reads the ninth integer argument (the pixel pointer)
from the guest stack, resolves it in guest memory and copies checked rows. The
driver adapter refuses a mismatched unpack alignment, skip/row state, nonzero
unpack-PBO or undersized host payload. The 3×2 synthetic pattern uses padded
rows, a sampler on unit one and a changing texel; over two guest lifecycles
the 512 rendered software pixels all have exact expected colors.

`eglGetProcAddress` returns only the ABI driver's registered **guest** EGL/GLES
thunks. Unimplemented functions, libc, Android services, and overlong or
unreadable guest input are not treated as successful lookups. The texture guest
now resolves and calls `glDrawArrays` indirectly before creating its context,
then verifies the same rendered texture. The shared Activity implementation
requires the installed-thunk callback (`9616f5b` or equivalent) and never
exposes a host function pointer.


`glDrawElements` uses a bounded uploaded element buffer, never a guest/host
client pointer. Byte offsets, u8/LE-u16 indices and the largest referenced
vertex are checked before GL draws. The last range maximum is cached per
buffer and invalidated only after a successful data replacement or sub-update.
The release-state ARM64 fixture exercises both index types (480 non-edge pixels),
rejects missing element buffer and indices that would overrun vertex storage,
then fixes one index with a real `glBufferSubData` and renders.

Guest uniforms include scalar and vector floats/ints, pointer-based arrays and
2×2/3×3/4×4 column-major matrices under a 16 KiB upload cap. Scalar float
parameters use AAPCS64 S0..S3 while the uniform location stays in W0. Checked
little-endian guest payloads become aligned host values before native GL.
The dedicated ARM64 scene translates a half-width quad to opposite ends of the
surface and changes its color through floating-point and integer uniforms:
512 offscreen software pixels, with explicit invalid-transpose and inactive
uniform-location controls.

The scoped state-query service returns actual viewport, scissor, depth, masks
and other explicitly sized ES2 values as checked guest bytes. Binding queries
return **guest** object names, and the advertised maximum 2D texture size and
attribute/unit counts cannot exceed this backend's admitted limits. Driver
shader/program compilation logs are length-limited with correct NUL handling.
The uniform fixture reads back active state while checking adjacent canary
bytes, requests a real failed-shader diagnostic in an eight-byte buffer, and
checks that an unsupported query neither succeeds nor changes its output.

`glGetString` copies the **real** driver vendor/renderer into bounded read-only
guest mappings. It reports the admitted partial ES2 / shader 1.00 profile,
not an underlying ES3 driver as full guest ES3; it advertises no extension
strings without implemented coverage. Repeated lookups validate content,
read-only status and mapping identity before returning the same guest pointer.
On context loss the call fails, rather than exposing a cached host pointer.

Guest `glReadPixels` supports an explicitly bounded **in-surface** rectangle,
RGBA/unsigned-byte and default framebuffer. It reads only that rectangle, then
writes the guest pixel rows without touching padding. Ordinary 1/2/4/8 pack
alignment is supported: an odd-width read may temporarily request tight native
rows, with the original alignment restored before returning. The fallback
presenter uses the same safe rule rather than failing solely on odd-width
8-byte alignment. Non-neutral skip/PBO state remains refused; ABI v1 continues to reject non-default framebuffers. The guest verifies a six-pixel crop crossing two
texture rows, padding/canaries, preserved pack state, and out-of-surface refusal.

### ES2 texture upload and mipmaps (bounded)

A texture can now own up to twelve levels (2048×2048 maximum at level zero,
smaller ceilings at each level), with one aggregate 32 MiB charged budget at
four bytes/pixel independent of actual guest format. Actual ES2 RGB/RGBA,
alpha/luminance/luminance-alpha U8 and RGB565/RGBA4444/RGBA5551 formats pass
checked copy lengths and native row alignment. The driver generates mipmaps
from allocated level zero, with every new level charged before the call;
explicit subuploads must stay in a previously defined compatible level. New
opcodes preserve the older C-table calls. Scalar and vector float/integer
texture parameters and their queries return real native results.

The original ARM64 `mips.c` fixture minifies a guest texture to its explicit
green/yellow RGB565 level, then generates red mips from its real base level.
Two contexts produce four swaps with 1024 exact software-Mesa pixels. It
additionally verifies one-pixel alpha/luminance/LA/4444/5551 uploads and
stale/invalid-level/extent refusals. Cubemaps, other compressed formats, arbitrary
ES3 formats, immutable storage and native PBO paths remain unsupported.

### ES2 render-to-texture (bounded)

The guest can generate, bind, delete and query its own framebuffer names,
attach a level-zero RGBA2D texture at COLOR_ATTACHMENT0 and query actual native
driver completeness. The texture stays charged to the same storage budget while
a non-current FBO retains it after deletion. Readback ABI v2 checks the expected
native binding and the *attachment* dimensions; the four-word v1 ABI is unchanged.
During fallback presentation the host temporarily selects the actual default
framebuffer and restores the guest binding even when the blit fails. This
does not add MRTs, per-target ES3 read/draw, arbitrary mip levels, hardware tests, or new extensions.

The freestanding AArch64 framebuffer fixture first clears the window blue, then
draws a scissored shader patch into a separate 4×4 texture, swaps in a 2×1 colour attachment to check real contents and changed bounds, restores the original, then swaps while the FBO is still
bound, samples the texture with a real shader and swaps again. Across two
contexts it checks 1,024 exact Mesa pixels plus missing-attachment, crop-bound,
deleted-texture, stale-name and failed-presentation controls. This is software
pbuffer evidence only, not a game or a visible Windows/Linux window.

The A5 renderbuffer path implements the C++ reference's three storage formats:
DEPTH_COMPONENT16, STENCIL_INDEX8 and DEPTH24_STENCIL8 (when the actual driver
accepts it). It bounds each dimension to 2048 and charges at most 32 MiB per
context for renderbuffer storage, retaining storage for attachments in other
FBOs after a guest name is deleted. The guest may attach depth, stencil or
combined depth/stencil at the supported combined framebuffer target. Colour
renderbuffers, MSAA, ES3-only draw/read targets and automatic format emulation
are **not** provided. The offscreen fixture tests separate depth/stencil: a
white shader fragment first fails and then passes each comparison according
to actual stored values. A driver reporting its normal framebuffer status is
required. Packed storage is an admitted request, not a portability promise.

### Owned NDK key input

A bounded NDK queue now carries basic physical Android key-down/up codes
alongside the existing motion handles, with real guest-visible key timing,
repeat count and source. Chronological merge uses pointer-first ordering for
identical timestamps. Capacity is reserved for each held key's release;
focus loss drops undelivered presses but sends one cancelled Up for each
pressed key that the guest had observed. UTF-16 text, IME, complex keyboard
layouts/modifier metadata and Android global input injection remain unsupported.
The freestanding AArch64 `input.c` check actually drains seven key/motion
events through guest import slots, verifies timestamps/repeat/cancel flags and
ensures unseen events are discarded. It does not capture physical input.

### ES2 vertex constants and state observations

Explicit VBO attributes accept the ES2 byte, short, fixed and float scalar
widths with alignment and byte-range checking. Guest scalar/array
glVertexAttrib*f[v] calls populate driver constant attributes, respecting the
independent AAPCS64 FP/integer register banks. Buffer/object identities,
glIsEnabled, program validation, source and precision queries, scalar
blend/depth/stencil state and float attribute-state queries are observation
paths backed by the native driver. Guest buffer names and attribute offsets
stay in the guest namespace; no host pointer is returned. The guest state.c
fixture draws a normalized SHORT quad using real constant attributes (512
exact software-Mesa pixels), checks source and compiler precision, object
creation/deletion, buffer size/usage and pointer offset. This is a scoped
ES2 route, not ES3 integer attributes/VAOs/client arrays or hardware results.

### Bounded shader reflection

Driver-backed GLES2 active uniform/attribute queries use all seven guest
arguments and write bounded name, type, size and optional length. Attached
shader names from the native driver are reverse-mapped to the existing guest
objects even after deferred shader deletion. Uniform float/int readback
resolves the actual native location through active program declarations and
exact indexed names (not guessed consecutive GL locations): one scalar,
vector, or matrix value with checked output width. Reflection is capped to
4096 inspected ES2 array elements and 256-byte names per query; unsupported
ES3 types fail explicitly and no caller pointer reaches the driver. The
original reflect.c guest observes real active declarations, two shader IDs,
truncated/zero-capacity names, matrix and individual array-element values,
with canaries and invalid-location controls. The same program renders 512
exact Mesa pixels. Repeated reflection cost is not a benchmark claim.

### EGL config/control routes and a real MSAA blocker

The optional, independently versioned EGL control table enumerates up to 64
actual native configs satisfying RGBA8 and the private
platform visual/window requirements. The guest receives opaque config
tokens, selects through real dimensions/sample/depth/stencil attributes, and
can enumerate them without receiving native pointers. Only one live
unshared ES2 context plus its compatible surface are admitted per driver.
A guest-created pbuffer is restricted to the explicitly headless host
target; its native swap does not increment visible-window frame metrics.
QueryContext, scoped vendor/version/client/extension strings, actual wait
and swap-interval calls, and ReleaseThread/unbind/rebind use the same private
owner.

The AArch64 eglcontrol.c fixture obtains a real **4×** config, verifies exact
agreement between EGL and GL sample counts, context/strings and release/rebind
state. However the pinned Mesa 25.0.7 surfaceless software driver returns
GL_INVALID_OPERATION for direct default MSAA readback. A separate direct
native diagnostic obtained a nominally successful framebuffer blit but
incorrect black rather than the synthetic red, even after a real EGL swap.
That resolve is **not shipped**. The readback ABI now explicitly rejects
multisample buffer reads instead of sending black pixels or silently replacing
the configuration. The guest observes GL_INVALID_OPERATION or EGL_BAD_MATCH;
no presented frame is counted. The fixture then *separately and explicitly*
requests a zero-sample config and verifies 512 exact pixels, plus an actual
3×2 headless pbuffer read/swap not counted as a window. This is not MSAA
pixel acceptance on Mesa or a physical Windows/ANGLE/Linux test. Shared
contexts, multiple concurrent surfaces, arbitrary Vulkan, ES3 contexts and
physical display are still not established.

### Owned looper, window metadata and sensor-less device

The NDK input adapter now has a real per-session looper token, checked
prepare/acquire/release and coalesced wake state. An identifier-style input
queue registration offers its actual pending logical motion/key readiness
through pollOnce and the registered guest data, returning fd=-1 because no
native fd is exposed. Optional outputs require complete aligned disjoint
4/4/8-byte guest destinations; invalid output cannot consume readiness.
Callback registrations remain outer owner-pump-only: pollOnce explicitly
rejects callback reentry rather than calling a guest PC recursively. Idle
polls wait up to the reference's 4 ms finite slice, not an indefinite native
Android fd select. No global OS input hook, arbitrary fd I/O, or sensor data
is supplied.

The scoped virtual device intentionally exposes no sensors: a distinct
manager token and zero enumeration with a null out list, no default sensor,
no created queue, invalid queue errors. Invalid sensor handles do not
return fabricated resolutions or readings. Window acquire/release track only
borrowed references and do not close host windows; native window query
reports real backing-surface width/height and declared RGBA8 format for the
owned window, explicitly refuses unknown metadata. JNI Surface translation
and CPU window lock are not implemented.

The actual AArch64 input guest now exercises nine delivered key/motion
events, noncallback poll ident/data, wake consumption, real bounded wait and
sensor absence. The eglcontrol guest checks actual 16×16 window metadata
and unknown-query canary, preserving C10's explicit MSAA readback blocker.
These are owned synthetic logical services, not proof of Android sensor
hardware, physical input, or a fully general event multiplexer.

### Framebuffer copies and actual ETC1

Bounded CopyTexImage2D/CopyTexSubImage2D use the driver's real current
read source: default drawable or owned single-sample color FBO. Source and
destination rectangles, mip storage charges and attached-texture feedback
are checked; the C10 multisample readback blocker is not circumvented.
No client pixel pointer or host texture identity crosses to the guest.

CompressedTexImage2D admits exactly ETC1 RGB blocks when the real native
driver exposes the OES ETC1 extension, with exact ceil(width/4)×ceil(height/4)
×8 byte length and conservative storage budget. The curated GLES extension
string and compressed-format query advertise ETC1 only when supported by
the native context; no other advertised extension, no ASTC/ETC2/S3TC
claim. Compressed subimage is explicitly refused as in the base OES ETC1
extension (not the optional separate sub-texture extension). See the
[Khronos ETC1 extension](https://registry.khronos.org/OpenGL/extensions/OES/OES_compressed_ETC1_RGB8_texture.txt).

The real AArch64 copy.c guest copies a default-framebuffer rectangle, changes
it with both default and owned-FBO subcopies, then uploads original synthetic
ETC1 blocks in individual mode with known base colors and table modifier.
Actual driver sampling of both copied and compressed textures matches 1,024
window-backbuffer Mesa pixels across four swaps; out-of-bounds/self-copy,
incorrect compressed length and unsupported compressed subimage controls
fail explicitly. This is software Mesa and not a physical GPU decoder or
game benchmark.

### Owned vertex arrays

Guest core/OES/EXT VAO spellings share the actual native vertex-array
implementation when the effective driver provides all four required
operations (ES3 core or real OES function table). Only validated OES
capability is offered in the curated extension string, not a general ES3 or
EXT claim. Array-buffer binding remains context-wide; element buffer,
attribute enable, checked offsets and formats belong to each VAO. Deleted
buffer names cannot resolve again, but byte mirrors/storage stay charged
while inactive VAOs retain them; the final reference release removes the
retired allocation. Binding/deletion restores the actual default object
state. Client-side pointers and ES3 integer attributes remain outside this route;
scoped divisor/instancing support is described separately below.

The original AArch64 vao.c selects two native array objects through the
three registered guest spellings, retires the first inactive object's
vertex/index-buffer names and then actually draws both objects. Driver
bindings return virtual guest IDs, not reusable GLuints; default restore
and stale-handle controls are verified. Two frames, 512 exact software-Mesa
pixels; the effective native backend in this test is ES3.2 core, not a
physical OES-only or EXT-only driver. A separate Rust control verifies that
retired byte charges survive inactive/active references until their final
release. This is not an ES3 compatibility or game performance claim.

### Scoped instancing

An owned VAO now includes native per-attribute divisors. Core and ANGLE
guest instancing names map to the effective driver's complete divisor +
arrays/elements table (core ES3 or actual ANGLE extension). The curated
string adds only this bounded ANGLE-shaped capability when all three
native functions exist. Both vertex-index and independent instance fetch
ranges are checked against the authoritative owned buffer mirrors (even
zero-instance index spans are bounded). A divisor greater than zero
selects floor(instance/divisor), including index zero for non-instanced draws.
Draw counts, instance counts and their product are capped; no client pointers,
unsigned-int index path, indirect draw, arbitrary ES3 or hardware result is
claimed.

The original instanced_scene.h synthetic guest uses four offset instances
and two color records with divisor two, checks invalid fifth instance and
oversized counts, and actually draws non-indexed core and indexed ANGLE
spellings across two 16×16 Mesa frames (512 exact pixels). The reusable
scene is intended for the later unified native Activity/worker canary; that
integration is separate from this standalone guest proof.

### Combined shared Activity proof

See [the owned shared Activity fixture](fixtures/shared-activity/README.md) for actual
JNI-attached worker asset/file/math and join followed by owner-only instanced
software EGL rendering, input-driven phase change, saved state and normal
JNI unload. A forbidden guest worker media call reaches zero backend calls
with clean cancellation. Not an installed APK or physical device result.
