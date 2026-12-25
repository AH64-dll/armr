//! Host-only installation of the real libc stack-protection data object.
//! No API reveals the secure guard to the host caller. No synthetic bypass or
//! executable import cell stands in for this read-only guest data symbol.
use crate::{ClockSource, Errno, Services};
use armr_memory::AddressSpace;
impl<C: ClockSource> Services<C> {
    /// Before running a guest, reserve an exact read-only 8-byte mapping in its
    /// own address space and return only the guest address for an explicit ELF
    /// host-symbol grant. The same session canary seeds attached TLS storage.
    pub fn install_global_stack_guard(
        &self,
        base: u64,
        mem: &mut AddressSpace,
    ) -> Result<u64, Errno> {
        self.threads
            .lock()
            .map_err(|_| Errno::IO)?
            .install_global_guard(base, mem)
    }
    /// Confirm the originally installed mapping still contains the intended
    /// session data, before supplying its address to an ELF host grant.
    pub fn global_stack_guard_address(&self, mem: &AddressSpace) -> Result<u64, Errno> {
        self.threads
            .lock()
            .map_err(|_| Errno::IO)?
            .global_guard_address(mem)
    }
}
