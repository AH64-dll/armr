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
