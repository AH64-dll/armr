# DX: Rust process outcome and worker admission

Reconstructed source after a cloud reset. **Not yet built or tested in its reconstructed form.** Rust owns one sticky terminal cause, cancellation and worker admission. Removed C++ per-worker request flags and duplicate exit status. Native CPU adapters read the Rust status. The same value closes guest worker admission under its registry lock. Cleanup without a guest exit has no invented status. Non-returning guest exit selects process-exit teardown instead of running ordinary guest finalizers on a cancelled CPU. Abort has no integer parameter and is treated as error 134. The existing conservative non-returning exit import still does not implement all libc exit/finalizer/stdio behavior.

Retain the verified DW build until DX is compiled and the actual independent Android application runs. See [remaining ownership](REMAINING-NATIVE-OWNERSHIP.md).
