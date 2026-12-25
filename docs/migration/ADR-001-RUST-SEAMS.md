# ADR-001: Rust workspace and safe first-party seams

Status: A1 initial source checkpoint; not runtime parity.
- Pinned toolchain Rust 1.85.1, minimum Rust 1.85, edition 2021. Rust stable/MSVC and Linux GNU targets.
- Dependency-free first-party foundation except explicit local crates. Preserve original C++/PowerShell entrypoints unchanged.
- Common Rust guest-address/range and error value contracts. Native bridge code retains its external translator/ANGLE C ABI, never assumes guest and host pointer equivalence.
- Read-only profile parsing and ZIP central-directory inspection are independent of actual extraction, APK signature checks and guest execution; declared metadata is untrusted. No APK is loaded.
- Stage A's first CLI is explicitly diagnostic, not a playable runtime. Running the old Windows launcher remains separate.
- Existing PvZ profile carries package_version 4.0.2 while README reports 3.18.0; preserve both strings pending lawful local package identification. Do not reinterpret that discrepancy as game support.
