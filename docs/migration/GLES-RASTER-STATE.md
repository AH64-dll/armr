# DS: move Android raster-state dispatch to Rust

Twenty Android GLES calls for blend, colour masks, clear values, depth, culling and stencil now share one typed Rust dispatch table. Rust interprets the ARM64 integer and floating-point calling convention and normalizes values; a small typed C++ boundary calls the actual GLES driver. The driver still owns rendering and validation. The Android application can retrieve errors from its active context instead of the launcher terminating.

**Reproduction via an actual ARM64 app:** On DR1 the new app stopped at `glDepthFunc(GL_TEXTURE_2D)` before it could handle the expected GLES error. On DS the app handled errors from deliberately unsupported depth, stencil and blend arguments and kept drawing. Its 1×1 framebuffer read [64,128,255,255] before and [64,64,255,255] after a green-only write. Run `./Run-Demo.sh --headless` in the Linux development package. The pure-native and mixed guest each completed all checks (445 and 451). An independent unmodified raylib Waving Cubes APK still rendered into the composited 1280×720 offscreen output and closed. Linux Rust unit checks: 169/169.

This migrates a family of guest calls, not all of GLES or all of ARMR. It is not a frame-rate claim. The local Linux checks used software graphics; Windows is cross-built and needs a real Windows machine.
