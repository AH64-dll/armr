# EE: ARM64 guest timer matches Android elapsed time

The production host supplied steady-clock nanoseconds but left Dynarmic's default published counter frequency at 600 MHz. An app using the counter and its advertised frequency therefore measured approximately five thirds of the actual elapsed time. The pinned frontend recognized the physical count but not CNTVCT_EL0. Android games, media and libraries may consult a CPU counter independently from libc. This fix is about correctness of that application-visible clock, not a measured change in FPS.

Rust now owns the process-wide native monotonic counter, anchored once to OS monotonic time where available. Both adapters advertise one billion ticks per second. The pinned guest decoder receives a precisely equivalent physical-counter read only for a virtual-counter read, as this runtime uses zero virtual offset. The original instruction word and all guest memory are unchanged. Other registers, writes and privileged operations are not implemented by this translation. Both host paths tell Dynarmic they use a wall clock, not an instruction-budget-based timer. See [Arm's generic timer frequency/count guide](https://support.arm.com/documentation/102379/0104/The-processor-timers/Count-and-frequency).

## Before/after in the same real ARM64 app

Our physical- and virtual-counter APKs are built with the official NDK r27d and Android aapt2. Each app times three sleeps, logs the independently observed Android monotonic and CPU-derived times and paints red/green based on its own verdict. No host-painted screenshots or prerecorded output.

| Linux run | Clock from Android, ms | Time computed from counter, ms | App |
|---|---|---|---|
| ED physical | 40.513 / 60.198 / 80.210 | 67.387 / 100.308 / 133.657 | red, all three checks failed |
| ED virtual | — | unsupported instruction | no frame |
| EE physical | 40.432 / 60.161 / 80.159 | 40.348 / 60.148 / 80.143 | green, all three passed |
| EE virtual | 40.362 / 60.141 / 80.149 | 40.278 / 60.128 / 80.131 | green, all three passed |

The Linux native CPU window showed red RGB(206,64,56) at every 1280×720 pixel on the old physical build, and green RGB(50,158,76) at every pixel for both new cases. The normal CLI launched them, delivered the guest's buffer, and returned cleanly; these finite headless runs close on the configured timeout. The separate owned-CPU C ABI stopped on the virtual instruction before; it now reaches the fixture's ordinary SVC, sees both requested counter values, and reads the *original unmodified* CNTVCT instruction as data.

The complete Rust native runtime passed 175 tests; additional package/regression evidence is listed in the handoff. This does not establish native Windows operation, any commercial game's frame rate, hardware-backed clocks, or general ARM system-register coverage. All code and tests were local. The source and build recipe are under examples/counter_clock.
