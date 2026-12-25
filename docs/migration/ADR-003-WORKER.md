# ADR-003: opt-in owned child supervisor

The original launcher remains the default. The experimental Rust CLI can launch a
separate instance of its own executable with the fixed trusted-fixture entrypoint:
`cargo build --release --locked -p armr-cli --features supervised-activity,import-apk`,
then `target/release/armr launch-owned-activity --trusted-owned-fixture <stage> [timeout-ms]`.
(Use release build flag for the release binary.)

The supervisor owns one process handle and checks its exit status, a deadline,
and a host-owned stop token. It never accepts an arbitrary process id or a
guest shell command; CLI route fixes both child executable and argument shape.
The child independently validates the exact staged ELF and rejects unknown
payloads. Parent propagates abnormal/late/failed exit instead of reporting
success. Deadline/Stop currently force-terminate the directly owned worker;
cooperative guest teardown, process-tree isolation and sandboxing are not
provided by this API. No new default features or dependencies.

Linux real release: owned staged CPU Activity returned its genuine three frames,
two touch events, saved-state and two destroys through child and exited zero.
1-ms deadline and nonexistent stage refused. Five launcher controls passed,
including actual child success/failure distinct, pre-start Stop, deadline and
external stop. MSVC Rust target Clippy passes source only, not native Windows
execution. This is a narrow first launcher containment/lifecycle step.
