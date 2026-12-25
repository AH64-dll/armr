//! Short, non-reentrant guest-memory transactions, not an operating-system lock.
//! A blocking Android import must release the view before a wait or file I/O,
//! then revalidate mapping identity/permissions inside its final callback.
use super::AddressSpace;
use std::sync::{Arc, Mutex};

/// Closed or poisoned memory broker. Never continue with stale process state.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct MemoryUnavailable;

/// Shared memory access without exposing a lock guard or CPU internals. Futures,
/// nested calls to this broker and blocking external operations do not belong in
/// callbacks. The returned value cannot borrow from the temporary guest view.
pub trait GuestMemoryBroker {
    fn with_read<T>(&self, f: impl FnOnce(&AddressSpace) -> T) -> Result<T, MemoryUnavailable>;
    fn with_write<T>(&self, f: impl FnOnce(&mut AddressSpace) -> T)
        -> Result<T, MemoryUnavailable>;
}
impl GuestMemoryBroker for Mutex<AddressSpace> {
    fn with_read<T>(&self, f: impl FnOnce(&AddressSpace) -> T) -> Result<T, MemoryUnavailable> {
        let view = self.lock().map_err(|_| MemoryUnavailable)?;
        Ok(f(&view))
    }
    fn with_write<T>(
        &self,
        f: impl FnOnce(&mut AddressSpace) -> T,
    ) -> Result<T, MemoryUnavailable> {
        let mut view = self.lock().map_err(|_| MemoryUnavailable)?;
        Ok(f(&mut view))
    }
}
impl<M: GuestMemoryBroker> GuestMemoryBroker for Arc<M> {
    fn with_read<T>(&self, f: impl FnOnce(&AddressSpace) -> T) -> Result<T, MemoryUnavailable> {
        (**self).with_read(f)
    }
    fn with_write<T>(
        &self,
        f: impl FnOnce(&mut AddressSpace) -> T,
    ) -> Result<T, MemoryUnavailable> {
        (**self).with_write(f)
    }
}
