# A5 remaining baseline-contract inventory

Scope: first-party C++ literal registrations counted in [COVERAGE.md](COVERAGE.md). The inventory covers named routes, not full API semantics or game compatibility. At the instancing checkpoint, 152/241 GLES registrations have scoped routes, 89 are not routed; EGL has 27/27 named scoped routes. The JNI Surface registration is the additional non-routed window symbol. Two CPU-window registrations explicitly return ENOSYS. A6 parity remains open.

Each group is an implementation backlog, not an assertion of equivalence. Prioritize based on owned real guest workloads and independently reproduced controls; retain C++ reference until measured parity.

## JNI Surface ownership (1)

Requires actual typed Java Surface/native window provenance; do not manufacture handles.

`ANativeWindow_fromSurface`.

## Uniform blocks / indexed state (10)

Requires bounded indexed buffer bindings, reflection and checked ranges. No general ES3 claim.

`glBindBufferBase`, `glBindBufferRange`, `glGetActiveUniformBlockName`, `glGetActiveUniformBlockiv`, `glGetActiveUniformsiv`, `glGetInteger64i_v`, `glGetIntegeri_v`, `glGetUniformBlockIndex`, `glGetUniformIndices`, `glUniformBlockBinding`.

## Mapped/immutable buffers (8)

Requires guest-owned staging and lifetime tracking, no host pointer exposure.

`glBufferStorage`, `glCopyBufferSubData`, `glFlushMappedBufferRange`, `glGetBufferPointerv`, `glMapBufferOES`, `glMapBufferRange`, `glUnmapBuffer`, `glUnmapBufferOES`.

## Sampler objects (10)

Requires virtual per-context object identity and native capability, not a fake no-op.

`glBindSampler`, `glDeleteSamplers`, `glGenSamplers`, `glGetSamplerParameterfv`, `glGetSamplerParameteriv`, `glIsSampler`, `glSamplerParameterf`, `glSamplerParameterfv`, `glSamplerParameteri`, `glSamplerParameteriv`.

## Split framebuffer / MRT / indexed masks (14)

Current single-sample color-only transfer is bounded; MSAA readback intentionally refuses unsupported resolve.

`glBlitFramebuffer`, `glClearBufferfi`, `glClearBufferfv`, `glClearBufferiv`, `glClearBufferuiv`, `glColorMaski`, `glDisablei`, `glDrawBuffers`, `glEnablei`, `glGetFragDataLocation`, `glInvalidateFramebuffer`, `glInvalidateSubFramebuffer`, `glIsEnabledi`, `glReadBuffer`.

## Advanced texture storage/3D/formats (13)

Requires block/row/slice layout, mip budget and native format/extension checks.

`glCompressedTexImage3D`, `glCompressedTexSubImage3D`, `glCopyTexSubImage3D`, `glGetInternalformativ`, `glGetTexLevelParameterfv`, `glGetTexLevelParameteriv`, `glTexBuffer`, `glTexImage3D`, `glTexStorage2D`, `glTexStorage2DEXT`, `glTexStorage3D`, `glTexStorage3DEXT`, `glTexSubImage3D`.

## Advanced vertex/index data (13)

Core and ANGLE-shaped instances already work within owned U8/U16 ranges. Base vertex, U32 indexes and integer attributes remain unproved.

`glDrawElementsBaseVertex`, `glDrawElementsBaseVertexOES`, `glDrawElementsInstancedBaseVertex`, `glDrawElementsInstancedBaseVertexOES`, `glDrawRangeElements`, `glDrawRangeElementsBaseVertex`, `glGetVertexAttribIiv`, `glGetVertexAttribIuiv`, `glVertexAttribI4i`, `glVertexAttribI4iv`, `glVertexAttribI4ui`, `glVertexAttribI4uiv`, `glVertexAttribIPointer`.

## Sync and owned wait semantics (6)

Requires scoped synchronization tokens, bounded stops, no driver pointers and actual owner affinity.

`glClientWaitSync`, `glDeleteSync`, `glFenceSync`, `glGetSynciv`, `glIsSync`, `glWaitSync`.

## Driver binaries / link parameters (4)

Driver binary provenance and size/format limits; do not advertise unsupported cache formats.

`glGetProgramBinary`, `glProgramBinary`, `glProgramParameteri`, `glShaderBinary`.

## Unsigned uniforms and remaining queries (11)

Requires checked array lengths, real driver values and conservative extension reporting.

`glGetInteger64v`, `glGetStringi`, `glGetUniformuiv`, `glUniform1ui`, `glUniform1uiv`, `glUniform2ui`, `glUniform2uiv`, `glUniform3ui`, `glUniform3uiv`, `glUniform4ui`, `glUniform4uiv`.

## Routed but intentionally constrained

- EGL single owned logical window and pbuffer/context state; hardware native ANGLE/X11/Wayland windows are not yet proven through an actual displayed guest. Context sharing, preservation of lost contexts, full driver WSI and native 4x resolved readback are unverified. The actual Mesa 4x readback is refused instead of silently downgrading to zero samples. No physical FPS or GPU comparison.
- NativeWindow logical metadata and borrowing references only; CPU lock/unlock/post are explicit unsupported paths. Baseline fake zero-return CPU lock does not supply pixels and is not an acceptance target.
- Texture upload uses checked legacy uncompressed formats and genuine ETC1 if the native driver exposes it. ETC1 base compressed subimage and other compression formats are refused.
- GLES uses bounded virtual resource IDs, native checked current-context access, scoped scalar state, GLSL, vertex/index streams, uniform updates/reflection, owned color FBOs, depth/stencil renderbuffer subset, 2D texture copies/mips, VAO and instancing. Actual software Mesa tests do not establish physical feature support, native hardware extension availability, arbitrary shader semantics or full OpenGL ES 2/3 conformance.
- Logical input is bounded pointer/key capture, queue/callback/poll/wake and lifecycle. Physical touch/controller/IME, arbitrary native fd registration and infinite blocking event loops are not proven. The virtual sensor device exposes no sensors; do not synthesize phantom hardware.
- OpenSL C++ has a silent timer path; Rust ports an owned timed discard queue with checked guest buffers and callback/position/Stop/retired-interface behavior. Actual audio output, AAudio, broad recording/volume/playback capability, OS audio devices, latency and quality are not provided. Stage B device audio is separate after the parity gate.
- The [combined owned SharedActivity canary](fixtures/shared-activity/README.md) now verifies real JNI-attached worker asset/file/math work, join, owner-thread EGL rendering driven by input, saved state, and teardown; the negative worker reaches neither backend nor swap. It does not establish arbitrary APK start, simultaneous media across live guest workers, same-session OpenSL, generic Android UI/runtime surfaces, Google services, game launch or native GPU speed. Scope remains source-owned diagnostic.
