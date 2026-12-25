# Startup TLS and guest libdl in one real loader state

Build four original ARM64 DSOs using the explicit offline Clang/LLD recipe:

```sh
python3 native/dynarmic-ffi/fixtures/tls_loader/build.py \
 --clang /path/to/clang --lld /path/to/ld.lld --out /new/output
cargo run -p armr-cpu --features native-jit --example fixture_tls_loader -- \
 /new/output/root.so /new/output/provider.so /new/output/late.so /new/output/new-tls.so
```

This is a real compiler-produced ABI control, not a simulated loader trace.
The root's constructor obtains a pending provider TLS symbol via guest dlopen
and dlsym and checks it equals the actual TLS variable address. Two attached
logical guest threads are then executed serially on the native backend with
separate TP mappings. Each observes original values, independently mutates
them, loads a TLS-free late DSO that references the existing startup TLS through
a genuine initial-exec relocation, and compares addresses and values via guest
dlsym. Twelve actual program-header callbacks verify static TLS module IDs
and current thread data pointers; ordinary late module TLS fields remain zero.
An attempt to load a new TLS-bearing DSO is refused rather than silently
enlarging all thread layouts. Missing TLS attachment and aliasing the other
thread's block are also refused.

The reusable Registry stage_static_tls and Handles new_startup path now
combines static-template creation with the same later loader namespace.
GuestLibDl attach_thread_with_tls pins the actual per-thread TLS mapping and
error buffer identities. IDs are stable within that explicitly admitted graph
only. Full dynamic TLS vectors, TLSDESC, loading late TLS-bearing modules,
general ART/Java, arbitrary Android APKs, concurrent hardware speed and native
Windows execution are not established.
