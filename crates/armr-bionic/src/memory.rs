//! Glue for the actual permission-checked Rust guest map; no host raw pointers.
use crate::{Errno, GuestMemory};
use armr_memory::{broker::GuestMemoryBroker, AddressSpace};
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
struct SharedView<'a, M: GuestMemoryBroker> {
    map: &'a M,
    generation: u64,
}
impl<M: GuestMemoryBroker> SharedView<'_, M> {
    fn read_view<T>(&self, op: impl FnOnce(&AddressSpace) -> Result<T, Errno>) -> Result<T, Errno> {
        self.map
            .with_read(|m| {
                if m.generation() != self.generation {
                    return Err(Errno::FAULT);
                }
                op(m)
            })
            .map_err(|_| Errno::IO)?
    }
    fn write_view<T>(
        &self,
        op: impl FnOnce(&mut AddressSpace) -> Result<T, Errno>,
    ) -> Result<T, Errno> {
        self.map
            .with_write(|m| {
                if m.generation() != self.generation {
                    return Err(Errno::FAULT);
                }
                op(m)
            })
            .map_err(|_| Errno::IO)?
    }
}
impl<M: GuestMemoryBroker> GuestMemory for SharedView<'_, M> {
    fn check_read(&self, a: u64, n: usize) -> Result<(), Errno> {
        self.read_view(|m| GuestMemory::check_read(m, a, n))
    }
    fn check_write(&self, a: u64, n: usize) -> Result<(), Errno> {
        self.read_view(|m| GuestMemory::check_write(m, a, n))
    }
    fn read(&self, a: u64, b: &mut [u8]) -> Result<(), Errno> {
        self.read_view(|m| GuestMemory::read(m, a, b))
    }
    fn write(&mut self, a: u64, b: &[u8]) -> Result<(), Errno> {
        self.write_view(|m| GuestMemory::write(m, a, b))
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
    /// Attach the session's separately reserved heap arena exactly once.
    /// Map reserve/ownership is coordinated by the loader, not the guest.
    pub fn install_heap(&self, heap: armr_memory::heap::GuestHeap) -> Result<(), Errno> {
        let mut h = self.heap.lock().unwrap_or_else(|p| p.into_inner());
        if h.is_some() {
            return Err(Errno::BUSY);
        }
        *h = Some(heap);
        Ok(())
    }
    fn allocate(
        &self,
        name: &str,
        a: [u64; 6],
        map: &mut AddressSpace,
    ) -> Result<crate::Return, crate::DispatchError> {
        let mut heap = self.heap.lock().unwrap_or_else(|p| p.into_inner());
        crate::alloc::invoke(
            heap.as_mut().ok_or(crate::DispatchError::HeapUnavailable)?,
            name,
            a,
            map,
        )
    }
    /// Install a session reserved anonymous VA arena (must belong to the same
    /// authoritative address space). Fixed-address guest replacement is refused.
    pub fn install_mappings(
        &self,
        maps: armr_memory::pages::AnonymousMappings,
    ) -> Result<(), Errno> {
        let mut m = self.mappings.lock().unwrap_or_else(|p| p.into_inner());
        if m.is_some() {
            return Err(Errno::BUSY);
        }
        *m = Some(maps);
        Ok(())
    }
    fn map_import(
        &self,
        name: &str,
        a: [u64; 6],
        map: &mut AddressSpace,
    ) -> Result<crate::Return, crate::DispatchError> {
        let mut m = self.mappings.lock().unwrap_or_else(|p| p.into_inner());
        Ok(crate::mappings::call(
            m.as_mut()
                .ok_or(crate::DispatchError::MappingsUnavailable)?,
            map,
            name,
            a,
        ))
    }
    /// Optional profile seeding by explicit guest name/value; never host environment.
    pub fn seed_environment(
        &self,
        name: &[u8],
        value: &[u8],
        map: &mut AddressSpace,
    ) -> Result<(), Errno> {
        let mut heap = self.heap.lock().unwrap_or_else(|p| p.into_inner());
        self.environment
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set(map, heap.as_mut().ok_or(Errno(12))?, name, value, true)
    }
    fn environment_import(
        &self,
        name: &str,
        a: [u64; 6],
        map: &mut AddressSpace,
    ) -> Result<crate::Return, crate::DispatchError> {
        let mut heap = self.heap.lock().unwrap_or_else(|p| p.into_inner());
        self.environment
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .run(
                map,
                heap.as_mut().ok_or(crate::DispatchError::HeapUnavailable)?,
                name,
                a,
            )
    }
    /// NativeActivity/JNI host owns the legitimate manager provenance. It can
    /// present this token via the activity struct after registering owned assets.
    pub fn asset_manager(&self) -> Result<u64, Errno> {
        self.assets
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .manager()
    }
    pub fn bind_asset(&self, name: &[u8], data: Vec<u8>) -> Result<(), Errno> {
        self.assets
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .bind(name, data)
    }
    fn asset_import(
        &self,
        name: &str,
        a: [u64; 6],
        map: &mut AddressSpace,
    ) -> Result<crate::Return, crate::DispatchError> {
        let mut heap = self.heap.lock().unwrap_or_else(|p| p.into_inner());
        self.assets.lock().unwrap_or_else(|p| p.into_inner()).run(
            map,
            heap.as_mut().ok_or(crate::DispatchError::HeapUnavailable)?,
            name,
            a,
        )
    }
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
        let result = if crate::assets::NAMES.contains(&name) {
            self.asset_import(name, a, map)?
        } else if crate::environment::NAMES.contains(&name) {
            self.environment_import(name, a, map)?
        } else if crate::mappings::NAMES.contains(&name) {
            self.map_import(name, a, map)?
        } else if crate::alloc::NAMES.contains(&name) {
            self.allocate(name, a, map)?
        } else {
            self.call(tid, name, a, map)?
        };
        validate_thread(map, storage, allocation)?;
        if let Some(errno) = result.set_errno {
            GuestMemory::write(map, storage, &errno.0.to_le_bytes())
                .map_err(|_| crate::DispatchError::InvalidThreadStorage)?;
        }
        Ok(result.x0)
    }
    /// Initialize guest errno and TPIDR stack guard using caller-owned, pinned storage.
    pub fn attach_thread_at(&self, addr: u64, map: &impl GuestMemoryBroker) -> Result<u32, Errno> {
        // Match dispatcher lock ordering: thread registry -> guest map.
        let mut t = self.threads.lock().unwrap_or_else(|p| p.into_inner());
        map.with_write(|m| {
            let allocation = m.allocation_id(addr, 64).map_err(|_| Errno::FAULT)?;
            t.attach_at(addr, allocation, m)
        })
        .map_err(|_| Errno::IO)?
    }
    /// Guest-session entry. Requires a pinned thread allocation and publishes libc
    /// errno into that thread's little-endian slot; pthread results preserve errno.
    pub fn invoke(
        &self,
        tid: u32,
        name: &str,
        a: [u64; 6],
        map: &impl GuestMemoryBroker,
    ) -> Result<u64, crate::DispatchError> {
        let (storage, allocation) = self
            .threads
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .begin_call(tid)?;
        let _lease = Lease(&self.threads, tid);
        let generation = map
            .with_read(|m| {
                validate_thread(m, storage, allocation)?;
                Ok(m.generation())
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??;
        let result = if crate::assets::NAMES.contains(&name) {
            map.with_write(|m| {
                validate_thread(m, storage, allocation)?;
                self.asset_import(name, a, m)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::environment::NAMES.contains(&name) {
            map.with_write(|m| {
                validate_thread(m, storage, allocation)?;
                self.environment_import(name, a, m)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::mappings::NAMES.contains(&name) {
            map.with_write(|m| {
                validate_thread(m, storage, allocation)?;
                self.map_import(name, a, m)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::alloc::NAMES.contains(&name) {
            map.with_write(|m| {
                validate_thread(m, storage, allocation)?;
                self.allocate(name, a, m)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::sync::NAMES.contains(&name) {
            self.synchronization
                .dispatch(tid, name, a, map, &self.clocks)?
        } else if name == "syscall" {
            self.syscall_shared(a, map)?
        } else {
            self.call(tid, name, a, &mut SharedView { map, generation })?
        };
        if let Some(e) = result.set_errno {
            map.with_write(|m| {
                validate_thread(m, storage, allocation)?;
                GuestMemory::write(m, storage, &e.0.to_le_bytes())
                    .map_err(|_| crate::DispatchError::InvalidThreadStorage)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??;
        } else {
            map.with_read(|m| validate_thread(m, storage, allocation))
                .map_err(|_| crate::DispatchError::MemoryUnavailable)??;
        }
        Ok(result.x0)
    }
    /// The legacy libc variadic syscall wrapper supports the AArch64 private
    /// futex operations 98/0x80 and 98/0x81 only at this checkpoint.
    fn syscall_shared(
        &self,
        a: [u64; 6],
        map: &impl GuestMemoryBroker,
    ) -> Result<crate::Return, crate::DispatchError> {
        use std::time::Duration;
        let result = (|| {
            if a[0] != 98 {
                return Err(Errno(38));
            }
            let load = |addr| {
                map.with_read(|m| {
                    let mut word = [0; 4];
                    GuestMemory::read(m, addr, &mut word)?;
                    let identity = m.allocation_id(addr, 4).map_err(|_| Errno::FAULT)?;
                    Ok((u32::from_le_bytes(word), identity))
                })
                .map_err(|_| Errno::IO)?
            };
            match a[2] as u32 {
                0x80 => {
                    let timeout = if a[4] == 0 {
                        None
                    } else {
                        let mut buf = [0; 16];
                        map.with_read(|m| GuestMemory::read(m, a[4], &mut buf))
                            .map_err(|_| Errno::IO)??;
                        let sec = i64::from_le_bytes(buf[..8].try_into().unwrap());
                        let ns = i64::from_le_bytes(buf[8..].try_into().unwrap());
                        if sec < 0 || !(0..1_000_000_000).contains(&ns) {
                            return Err(Errno::INVAL);
                        }
                        let n = sec
                            .checked_mul(1_000_000_000)
                            .and_then(|x| x.checked_add(ns))
                            .ok_or(Errno::OVERFLOW)?;
                        Some(Duration::from_nanos(n as u64))
                    };
                    self.futexes
                        .wait_identified(a[1], a[3] as u32, timeout, load)
                        .map(|()| 0)
                }
                0x81 => {
                    if (a[3] as i32) < 0 {
                        return Err(Errno::INVAL);
                    }
                    self.futexes
                        .wake_identified(a[1], a[3] as u32, load)
                        .map(u64::from)
                }
                _ => Err(Errno(38)),
            }
        })();
        Ok(crate::Return::from_libc(result))
    }
    /// Preferred multithreaded entry. No memory lock is held across host
    /// syscalls or nanosleep; mapping generation is verified on every copy.
    pub fn call_shared(
        &self,
        tid: u32,
        name: &str,
        a: [u64; 6],
        map: &impl GuestMemoryBroker,
    ) -> Result<crate::Return, crate::DispatchError> {
        let generation = map
            .with_read(AddressSpace::generation)
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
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
