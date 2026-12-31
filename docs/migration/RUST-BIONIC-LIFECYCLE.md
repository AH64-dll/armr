# DZ: Rust owns native Bionic process lifecycle

Rust owns initialization phases, operation admission and the ordered, retryable teardown of the native Bionic runtime. It seals new workers and guest thread attachments together after orderly ownership checks pass. Ordinary preflight refusal leaves the runtime open so the current owners can detach. Actual terminal process exit remains distinct. Native OS, JNI, graphics and audio work is still done by the appropriate existing backends. This is a first-party ownership migration, not a complete Rust rewrite.

## Linux reproduction and evidence

Link `fixtures/migration/bionic-lifecycle/host_gate.cpp` instead of the sample main in the ArmrBionicFilesSmoke target against the same-revision ArmrRuntimeCore, Dynarmic and Rust runtime. Give the executable a writable private test directory; select SDL offscreen and software GLES. The fixture uses two real host threads and the ordinary public runtime calls. Only direct attachment is attempted after close, never guest execution.

| Same fixture | Foreign thread attached | First ordinary close | After foreign detach | New attachment after close |
|---|---|---|---|---|
| DY, before | yes | incorrectly succeeded | already closed | incorrectly succeeded |
| DZ, rebuilt | yes | refused with attached=1 diagnostic | succeeded | refused: guest thread admission is closed |

Both native Linux host executables were rebuilt. The Rust runtime crate passed 174/174 tests. These were actual installed-package regressions, not a count of implemented symbols:
- Unmodified Sokol clear Android game (normal local-APK prepare/run): clean close; 743 guest frames; software host output swapped 250 times. Its 1280×720 captured surface and host window contained precisely RGB (255,3,0) and (255,13,0), respectively, at all pixels, as expected for different phases of the stock sample.
- Unmodified raylib Snake Android game: 199 frames; original game logged successful window closure. Its offscreen board contained the original grid and colored snake.
- Owned ARM64 demo: 449 in-app CHECK passes, zero CHECK failures, normal scripted shutdown.
- Desktop JNI interoperability fixture on actual Linux OpenJDK 21: 16 primitive field operations, 2 reference operations, Java-side verification and cleanup passed. Desktop OpenJDK is not Android ART.

This is offscreen Linux Mesa evidence. No commercial-game FPS, translated Windows hardware execution, visible physical screen, physical speaker, certified Google services or broad Android API compatibility is claimed. For the current ownership inventory see REMAINING-NATIVE-OWNERSHIP.md.
