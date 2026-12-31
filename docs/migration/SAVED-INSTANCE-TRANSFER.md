# Guest-owned NativeActivity saved-instance bytes

The Android native `onSaveInstanceState` ABI returns a pointer and writes a
LP64 size_t. The runtime's Activity owner must copy the declared bytes then
free the returned malloc allocation exactly once. The new Rust
`saved_transfer::take_saved` helper implements only that byte transfer;
it never opens files, creates an app-visible save file or claims system
bundle persistence.

The 1 MiB bound is the existing `armr_android::native::MAX_SAVED_BYTES`.
A non-null pointer must be the **exact base of a currently live readable**
guest allocation from the actual Rust-dispatched malloc-family imports
(`malloc`, `calloc`, `realloc(NULL,...)`, aligned allocators); reallocating
a live allocation preserves its original ownership even if relocated. The
ordinary Normal/Zero allocation Kind alone does not establish ownership,
because internal JNI/host objects may use those Kinds too. Those objects,
pinned storage, mappings, foreign/interior/freed addresses and sizes
beyond the logical allocation are refused. Allocator alignment/fidelity
padding is not part of the returned state.

The owner checks the live allocation and reads its backing bytes under
one exclusive real heap guard. There is no guest-to-host pointer cast or
recursive checked-address-space read. Only successful copy plus release
returns data; failed validation/copy/release cannot publish an incomplete
result or consume a different allocation. Non-null malloc(0) + size zero
is a free-only transfer. NULL + zero is the no-state path handled by the
Activity ABI, not a malloc transfer.

This is intentionally conservative: internal ordinary allocations returned
by other legacy libc wrappers have not all been audited for explicit
malloc ownership, and are not accepted as saved-state transfers. C pointer
validity is still based on the **current** live allocation; an invalid
stale pointer numerically reused for a later valid allocation cannot be
distinguished from its new owner by the raw C ABI. The app must relinquish
all access when it returns a saved-state block; use-after-transfer is not
valid guest behavior.

Lifecycle delivery, optional restoration into host-owned pinned guest
storage, and package session persistence are separately owned by the
native Activity adapter. A normal application disk save is not evidence
of this native transfer, and Windows/physical-device behavior is not
implied by Linux virtual-guest checks.
