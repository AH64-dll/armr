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
struct Lease<'a>(&'a std::sync::Mutex<crate::tls::Threads>, u32);
impl Drop for Lease<'_> {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .end_call(self.1);
    }
}
fn validate_thread(
    map: &AddressSpace,
    storage: u64,
    allocation: u64,
) -> Result<(), crate::DispatchError> {
    if map.allocation_id(storage, 64).ok() != Some(allocation)
        || map.check_write(storage, 64).is_err()
    {
        Err(crate::DispatchError::InvalidThreadStorage)
    } else {
        Ok(())
    }
}
impl<C: armr_platform::ClockSource> crate::Services<C> {
    /// Single owning CPU uses a unique mutable map while stopped at a host
    /// boundary. This path never takes a process-wide memory mutex.
    pub fn attach_serial(&self, addr: u64, map: &mut AddressSpace) -> Result<u32, Errno> {
        let allocation = map.allocation_id(addr, 64).map_err(|_| Errno::FAULT)?;
        self.threads
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .attach_at(addr, allocation, map)
    }
    pub fn invoke_serial(
        &self,
        tid: u32,
        name: &str,
        a: [u64; 6],
        map: &mut AddressSpace,
    ) -> Result<u64, crate::DispatchError> {
        let (storage, allocation) = self
            .threads
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .begin_call(tid)?;
        let _lease = Lease(&self.threads, tid);
        validate_thread(map, storage, allocation)?;
        let result = self.call(tid, name, a, map)?;
        validate_thread(map, storage, allocation)?;
        if let Some(errno) = result.set_errno {
            GuestMemory::write(map, storage, &errno.0.to_le_bytes())
                .map_err(|_| crate::DispatchError::InvalidThreadStorage)?;
        }
        Ok(result.x0)
    }
    /// Initialize guest errno and TPIDR stack guard using caller-owned, pinned storage.
    pub fn attach_thread_at(
        &self,
        addr: u64,
        map: &std::sync::Mutex<AddressSpace>,
    ) -> Result<u32, Errno> {
        // Match dispatcher lock ordering: thread registry -> guest map.
        let mut t = self.threads.lock().unwrap_or_else(|p| p.into_inner());
        let mut m = map.lock().unwrap_or_else(|p| p.into_inner());
        let allocation = m.allocation_id(addr, 64).map_err(|_| Errno::FAULT)?;
        t.attach_at(addr, allocation, &mut *m)
    }
    /// Guest-session entry. Requires a pinned thread allocation and publishes libc
    /// errno into that thread's little-endian slot; pthread results preserve errno.
    pub fn invoke(
        &self,
        tid: u32,
        name: &str,
        a: [u64; 6],
        map: &std::sync::Mutex<AddressSpace>,
    ) -> Result<u64, crate::DispatchError> {
        let (storage, allocation) = self
            .threads
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .begin_call(tid)?;
        let _lease = Lease(&self.threads, tid);
        let generation = {
            let m = map.lock().unwrap_or_else(|p| p.into_inner());
            validate_thread(&m, storage, allocation)?;
            m.generation()
        };
        let result = self.call(tid, name, a, &mut SharedView { map, generation })?;
        {
            let mut m = map.lock().unwrap_or_else(|p| p.into_inner());
            validate_thread(&m, storage, allocation)?;
            if let Some(e) = result.set_errno {
                GuestMemory::write(&mut *m, storage, &e.0.to_le_bytes())
                    .map_err(|_| crate::DispatchError::InvalidThreadStorage)?;
            }
        }
        Ok(result.x0)
    }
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
