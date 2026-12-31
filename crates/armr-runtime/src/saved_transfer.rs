//! Native Activity state transfer, distinct from package-owned persistent files.
//! Android's onSaveInstanceState contract transfers a malloc-owned guest block
//! to the owner, which copies only the declared bytes and frees that block.
use crate::Runtime;
use armr_android::native::{AbiError, MAX_SAVED_BYTES};

pub(crate) fn take_saved(runtime: &Runtime, address: u64, len: usize) -> Result<Vec<u8>, AbiError> {
    let heap = runtime.host.heap().ok_or(AbiError::Memory)?;
    heap.write()
        .take_guest_malloc(address, len, MAX_SAVED_BYTES)
        .map_err(|_| AbiError::SavedState)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{
        heap::{Heap, Kind, WritePolicy},
        testing::Guest,
    };

    // Exercise actual Rust-dispatched guest malloc/free/realloc with the
    // production backing allocator, not a test-only malloc/ownership oracle.
    #[test]
    fn guest_saved_transfer_takes_exact_owned_logical_bytes_once() {
        let heap = Heap::new(0x1000_0000, MAX_SAVED_BYTES * 4, [0; 3]).unwrap();
        let mut guest = Guest::new();
        guest.runtime.host.heap = &heap;
        let rt = &guest.runtime;
        let malloc = guest.call("malloc", &[12]);
        assert_ne!(malloc, 0);
        let marker = [0, 0xff, 0x41, 0x51, 1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(
            heap.store(malloc, &marker, None, WritePolicy::Checked, None, None),
            1
        );
        let count = heap.read().count();
        for (at, size) in [
            (0, 0),
            (malloc + 1, 11),
            (malloc, 13),
            (malloc, MAX_SAVED_BYTES + 1),
            (0xdead_beef, 1),
        ] {
            assert_eq!(take_saved(rt, at, size), Err(AbiError::SavedState));
            assert_eq!(heap.read().count(), count);
        }
        // A non-readable logical range cannot be copied even though an arena
        // page happens to remain backed.
        heap.write().protect(malloc, 12, 0, false).unwrap();
        assert_eq!(take_saved(rt, malloc, 12), Err(AbiError::SavedState));
        heap.write().protect(malloc, 12, 3, false).unwrap();
        // A release metadata failure must not report a transfer or consume
        // the allocation. The next attempt can still read the original bytes.
        heap.write().inject = Some(0);
        assert_eq!(take_saved(rt, malloc, 12), Err(AbiError::SavedState));
        assert_eq!(heap.read().count(), count);
        assert_eq!(take_saved(rt, malloc, 12).unwrap(), marker);
        assert_eq!(heap.read().count(), count - 1);
        assert_eq!(take_saved(rt, malloc, 12), Err(AbiError::SavedState));

        // Host ordinary allocations are not malloc ownership merely because
        // their allocation Kind is Normal/Zero. Pinned and mapping storage
        // cannot be returned as a saved-state payload either.
        let host = heap.write().alloc(32, 16, Kind::Zero, 0);
        let pinned = heap.write().alloc(32, 16, Kind::Pinned, 0);
        let mapping = heap.write().alloc(4096, 4096, Kind::Mapping(3), 0);
        for p in [host, pinned, mapping] {
            assert_ne!(p, 0);
            assert_eq!(take_saved(rt, p, 4), Err(AbiError::SavedState));
        }
        // Reallocating an internal ordinary pointer cannot manufacture
        // guest-malloc ownership, whether the allocator moves it or not.
        let host_resized = guest.call("realloc", &[host, 8192]);
        assert_ne!(host_resized, 0);
        assert_eq!(take_saved(rt, host_resized, 4), Err(AbiError::SavedState));
        heap.write().release(host_resized, false).unwrap();
        heap.write().release(pinned, true).unwrap();
        heap.write().unmap(mapping, 4096, false).unwrap();

        let zero = guest.call("malloc", &[0]);
        assert_ne!(zero, 0);
        assert_eq!(take_saved(rt, zero, 0).unwrap(), Vec::<u8>::new());
        assert_eq!(take_saved(rt, zero, 0), Err(AbiError::SavedState));

        let moved = guest.call("calloc", &[4, 4]);
        let blocker = guest.call("malloc", &[32]);
        assert_ne!(moved, 0);
        assert_ne!(blocker, 0);
        let resized = guest.call("realloc", &[moved, 8192]);
        assert_ne!(resized, 0);
        assert_ne!(resized, moved);
        assert_eq!(take_saved(rt, moved, 16), Err(AbiError::SavedState));
        assert_eq!(take_saved(rt, resized, 16).unwrap(), [0; 16]);
        guest.call("free", &[blocker]);
        let from_null = guest.call("realloc", &[0, 3]);
        assert_ne!(from_null, 0);
        assert_eq!(
            heap.store(from_null, b"abc", None, WritePolicy::Checked, None, None),
            1
        );
        assert_eq!(take_saved(rt, from_null, 3).unwrap(), b"abc");

        let big = guest.call("malloc", &[(MAX_SAVED_BYTES + 1) as u64]);
        assert_ne!(big, 0);
        assert_eq!(
            take_saved(rt, big, MAX_SAVED_BYTES + 1),
            Err(AbiError::SavedState)
        );
        guest.call("free", &[big]);
        assert_eq!(guest.call("posix_memalign", &[guest.data, 64, 16]), 0);
        let aligned = u64::from_le_bytes(guest.bytes(guest.data, 8).try_into().unwrap());
        assert_ne!(aligned, 0);
        assert_eq!(aligned % 64, 0);
        assert_eq!(take_saved(rt, aligned, 0).unwrap(), []);
        assert_eq!(heap.read().count(), 0);
        assert!(heap.write().check());
    }
}
