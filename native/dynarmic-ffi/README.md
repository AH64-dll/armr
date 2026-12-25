# Stage A1 CPU bridge

This is a **borrowed, same-process migration adapter**, not a new JIT. Compile
`legacy_adapter.cpp` into an owner of the existing C++ session, ask for ABI
version 1, then borrow the existing session with `armr::borrow_legacy_session`.
Only that owner may create and destroy sessions. The borrower must not outlive
the session, modules, imports, heap, or code library. All calls are externally
serialized except a live owner may request a halt from another thread. No
foreign call is allowed after destruction. Reserve 0 for all ABI fields marked
reserved. The 4096 argument cap is a bridge resource limit, not an Android limit.

A failed guest call never yields a successful return value. Diagnostics are
local, bounded, and may contain guest-specific details: do not publish them.
Rust obtains a borrowed function table at integration; there is deliberately no
automatic library download or discovery from search paths. The currently
implemented native route delegates all instruction execution to the baseline
session. No A2 ELF parity or Linux JIT execution is implied. Native ownership,
safe cross-thread Stop handles and a standalone Rust-created session remain
separate integration work.

The native owner must disable the legacy "renew total budget after slice" mode
when a finite per-call total is required. The bridge does not override an
owner's slice callbacks; the limit counts translated ticks, not wall time.

## Standalone Rust-owned CPU (opt-in)

`armr_owned.h` is a second API, not a requirement to build or link the legacy
adapter. The Rust owner creates a checked single-core Dynarmic session from
Rust-managed guest mappings. `run` executes actual ARM64 in bounded translated
tick slices; each supervisor call yields back to the owner with all registers
and the post-SVC PC. Only the owner dispatches known services. Unsupported
instructions, non-executable PC, out-of-range data accesses and host failures
never count as guest success. The initial backend has no fastmem or direct page
table. It refuses W+X mappings, flushes translated code and exclusive state
after host memory edits, and exposes a one-way cross-thread cancellation token.
It is not a process sandbox. Multi-core shared memory and monitors, performance
equivalence, and general Android execution have not been established.

Supply CMake, a C++20 host compiler, Boost headers and the project-pinned Dynarmic
checkout `9d4582339990d4eae53f1dc7160686920fc2075c`. No runtime download and
no dependency on this library in the default Rust workspace build.

```sh
# Confirm the pin in the supplied checkout, not merely the directory name.
test "$(git -C "$DYNARMIC" rev-parse HEAD)" = 9d4582339990d4eae53f1dc7160686920fc2075c
cmake -S native/dynarmic-ffi -B out/armr-jit -G Ninja \
  -DCMAKE_BUILD_TYPE=Release -DARMR_DYNARMIC_SOURCE="$DYNARMIC"
cmake --build out/armr-jit --target armr_dynarmic_owned --parallel 3
export RUSTFLAGS="-L native=$PWD/out/armr-jit"
export LD_LIBRARY_PATH="$PWD/out/armr-jit${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
cargo test --locked -p armr-cpu --features native-jit
# Input must be a self-authored, zero-dependency ELF with no constructor.
cargo run --locked -p armr-cpu --features native-jit --example fixture_call -- /path/to/owned.elf 19 31
```

Linux validation used Rust 1.85.1, GCC 14, Boost 1.83, CMake 3.31.6 and Ninja.
`fixture_call` only accepts a bounded single-routine case using its own mapped
return trampoline, not an APK or arbitrary Android host services. For native
Windows use the checked-out pin, MSVC x64, and the matching import library and
DLL search path; actual native Windows execution is still a separate gate.
