//! Glue for the actual permission-checked Rust guest map; no host raw pointers.
use crate::{Errno, GuestMemory};
use armr_memory::AddressSpace;
impl GuestMemory for AddressSpace {
    fn check_read(&self, a: u64, n: usize) -> Result<(), Errno> {
        if a == 0 && n != 0 {
            return Err(Errno::FAULT);
        }
        AddressSpace::check_read(self, a, n).map_err(|_| Errno::FAULT)
    }
    fn check_write(&self, a: u64, n: usize) -> Result<(), Errno> {
        if a == 0 && n != 0 {
            return Err(Errno::FAULT);
        }
        AddressSpace::check_write(self, a, n).map_err(|_| Errno::FAULT)
    }
    fn read(&self, a: u64, b: &mut [u8]) -> Result<(), Errno> {
        if a == 0 && !b.is_empty() {
            return Err(Errno::FAULT);
        }
        AddressSpace::read(self, a, b).map_err(|_| Errno::FAULT)
    }
    fn write(&mut self, a: u64, b: &[u8]) -> Result<(), Errno> {
        if a == 0 && !b.is_empty() {
            return Err(Errno::FAULT);
        }
        AddressSpace::write(self, a, b).map_err(|_| Errno::FAULT)
    }
}

/// Short-lived map view for one import. Do not hold the process-wide memory
/// mutex across blocking file operations, waits, or the guest-to-host call.
/// Conservatively fail on any map/protect/unmap during the import rather
/// than write into a newly allocated mapping at a recycled guest address.
struct SharedView<'a> {
    map: &'a std::sync::Mutex<AddressSpace>,
    generation: u64,
}
impl SharedView<'_> {
    fn with<T>(&self, op: impl FnOnce(&mut AddressSpace) -> Result<T, Errno>) -> Result<T, Errno> {
        let mut map = self.map.lock().unwrap_or_else(|p| p.into_inner());
        if self.generation != map.generation() {
            return Err(Errno::FAULT);
        }
        op(&mut map)
    }
}
impl GuestMemory for SharedView<'_> {
    fn check_read(&self, a: u64, n: usize) -> Result<(), Errno> {
        self.with(|m| GuestMemory::check_read(m, a, n))
    }
    fn check_write(&self, a: u64, n: usize) -> Result<(), Errno> {
        self.with(|m| GuestMemory::check_write(m, a, n))
    }
    fn read(&self, a: u64, b: &mut [u8]) -> Result<(), Errno> {
        self.with(|m| GuestMemory::read(m, a, b))
    }
    fn write(&mut self, a: u64, b: &[u8]) -> Result<(), Errno> {
        self.with(|m| GuestMemory::write(m, a, b))
    }
}
impl<C: armr_platform::ClockSource> crate::Services<C> {
    /// Preferred multithreaded entry. No memory lock is held across host
    /// syscalls or nanosleep; mapping generation is verified on every copy.
    pub fn call_shared(
        &self,
        tid: u32,
        name: &str,
        a: [u64; 6],
        map: &std::sync::Mutex<AddressSpace>,
    ) -> Result<crate::Return, crate::DispatchError> {
        let generation = map.lock().unwrap_or_else(|p| p.into_inner()).generation();
        self.call(tid, name, a, &mut SharedView { map, generation })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use armr_memory::Permissions;
    use std::sync::Mutex;
    #[test]
    fn fresh_mapping_at_same_address_never_gets_old_writeback() {
        let mut map = AddressSpace::new(64, 1);
        map.map(128, 64, Permissions::RW, &[]).unwrap();
        let generation = map.generation();
        let map = Mutex::new(map);
        let mut v = SharedView {
            map: &map,
            generation,
        };
        v.check_write(128, 4).unwrap();
        {
            let mut m = map
                .try_lock()
                .expect("no held memory lock between guest copies");
            m.unmap(128).unwrap();
            m.map(128, 64, Permissions::RW, &[0x77; 64]).unwrap();
        }
        assert_eq!(v.write(128, b"oops"), Err(Errno::FAULT));
        let mut b = [0; 4];
        map.lock().unwrap().read(128, &mut b).unwrap();
        assert_eq!(b, [0x77; 4]);
    }
}
