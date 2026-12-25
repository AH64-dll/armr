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
    allocation: &armr_memory::MappingKey,
) -> Result<(), crate::DispatchError> {
    if !allocation.matches(map, storage, 64) || map.check_write(storage, 64).is_err() {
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
    /// Trusted host lifecycle boundary only (e.g. NativeActivity saved-state
    /// handoff). Caller first enforces its application-specific byte limit and
    /// holds a short exclusive authoritative map view while taking the exact
    /// live, nonpinned guest malloc allocation. Never a host pointer; failed
    /// validation/read returns no bytes and does not release the allocation.
    pub fn take_guest_allocation(
        &self,
        addr: u64,
        len: usize,
        map: &mut AddressSpace,
    ) -> Result<Vec<u8>, crate::DispatchError> {
        self.heap
            .lock()
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?
            .as_mut()
            .ok_or(crate::DispatchError::HeapUnavailable)?
            .take_bytes(map, addr, len)
            .map_err(crate::DispatchError::HeapFault)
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
    /// Install a session reserved mapping VA arena (must belong to the same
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
    fn prepare_mapping(
        &self,
        name: &str,
        a: [u64; 6],
        capacity: usize,
    ) -> Result<Option<crate::mappings::Snapshot<'_>>, crate::DispatchError> {
        // Availability first; never read disk if the session did not install
        // an arena. The one-time installed arena cannot be removed or replaced.
        if self
            .mappings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_none()
        {
            return Err(crate::DispatchError::MappingsUnavailable);
        }
        if !crate::mappings::is_private_file(name, a) {
            return Ok(None);
        }
        // No guest map lock here. Serialize only this session's temporary file
        // snapshots, keeping their total in-flight staging at one bounded buffer.
        let reservation = self
            .snapshot_gate
            .lock()
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
        Ok(Some(crate::mappings::Snapshot {
            bytes: crate::mappings::private_snapshot(self, a, capacity),
            _reservation: reservation,
        }))
    }
    fn map_import(
        &self,
        name: &str,
        a: [u64; 6],
        map: &mut AddressSpace,
        snapshot: Option<crate::mappings::Snapshot<'_>>,
    ) -> Result<crate::Return, crate::DispatchError> {
        let mut m = self.mappings.lock().unwrap_or_else(|p| p.into_inner());
        Ok(crate::mappings::call(
            m.as_mut()
                .ok_or(crate::DispatchError::MappingsUnavailable)?,
            map,
            name,
            a,
            snapshot
                .as_ref()
                .map(|s| s.bytes.as_deref().map_err(|e| *e)),
        ))
    }
    /// Entire host directory enumeration is staged outside the guest map
    /// broker. Only one bounded snapshot in flight per session; no open host
    /// directory stream or host pointer retained in guest DIR state.
    fn prepare_directory(
        &self,
        path: Result<Vec<u8>, Errno>,
    ) -> Result<crate::directories::Snapshot<'_>, crate::DispatchError> {
        if self
            .heap
            .lock()
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?
            .is_none()
        {
            return Err(crate::DispatchError::HeapUnavailable);
        }
        let reservation = self
            .directory_gate
            .lock()
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
        let entries = path.and_then(|path| {
            self.directories
                .lock()
                .map_err(|_| Errno::IO)?
                .available()?;
            self.grants.lock().map_err(|_| Errno::IO)?.entries(&path)
        });
        Ok(crate::directories::Snapshot {
            entries,
            _reservation: reservation,
        })
    }
    fn directory_import(
        &self,
        name: &str,
        a: [u64; 6],
        map: &mut AddressSpace,
        prepared: Option<crate::directories::Snapshot<'_>>,
    ) -> Result<crate::Return, crate::DispatchError> {
        let mut heap = self
            .heap
            .lock()
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
        self.directories
            .lock()
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?
            .call(name, a, prepared, map, heap.as_mut())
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
    /// Host-side Java adapter shares the authenticated immutable catalog.
    /// This is not a guest import or a filesystem lookup.
    pub fn read_bound_asset(&self, name: &[u8]) -> Result<Option<std::sync::Arc<[u8]>>, Errno> {
        self.assets.lock().map_err(|_| Errno::IO)?.read_bound(name)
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
        let mut threads = self.threads.lock().unwrap_or_else(|p| p.into_inner());
        threads.prepare_guard()?;
        threads.attach_at(addr, map)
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
        validate_thread(map, storage, &allocation)?;
        let result = if crate::assets::NAMES.contains(&name) {
            self.asset_import(name, a, map)?
        } else if crate::environment::NAMES.contains(&name) {
            self.environment_import(name, a, map)?
        } else if crate::directories::NAMES.contains(&name) {
            let prepared = if name == "opendir" {
                Some(self.prepare_directory(crate::grants::guest_name(map, a[0]))?)
            } else {
                None
            };
            self.directory_import(name, a, map, prepared)?
        } else if crate::signals::NAMES.contains(&name) {
            let mut threads = self
                .threads
                .lock()
                .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
            self.signals
                .lock()
                .map_err(|_| crate::DispatchError::MemoryUnavailable)?
                .call_mapped(tid, &mut threads, name, a, map)
        } else if crate::calendar::NAMES.contains(&name) {
            let prepared = crate::calendar::stage(name, a, map)
                .and_then(|input| crate::calendar::compute(name, input));
            self.commit_calendar(tid, name, prepared, map)?
        } else if crate::mappings::NAMES.contains(&name) {
            let snapshot = self.prepare_mapping(name, a, map.remaining_bytes())?;
            self.map_import(name, a, map, snapshot)?
        } else if crate::alloc::NAMES.contains(&name) {
            self.allocate(name, a, map)?
        } else {
            self.call(tid, name, a, map)?
        };
        validate_thread(map, storage, &allocation)?;
        if let Some(errno) = result.set_errno {
            GuestMemory::write(map, storage, &errno.0.to_le_bytes())
                .map_err(|_| crate::DispatchError::InvalidThreadStorage)?;
        }
        Ok(result.x0)
    }
    /// Typed host import for a genuinely stopped serial CPU. Scalar imports
    /// retain their established return and errno conventions.
    #[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
    pub(crate) fn invoke_registers_serial(
        &self,
        tid: u32,
        name: &str,
        r: &mut armr_cpu::owned::Registers,
        map: &mut AddressSpace,
    ) -> Result<(), crate::DispatchError> {
        if !crate::frame_required(name) {
            r.x[0] = self.invoke_serial(tid, name, r.x[..6].try_into().unwrap(), map)?;
            return Ok(());
        }
        let (storage, allocation) = self
            .threads
            .lock()
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?
            .begin_call(tid)?;
        let _lease = Lease(&self.threads, tid);
        validate_thread(map, storage, &allocation)?;
        if r.thread_pointer != storage {
            return Err(crate::DispatchError::InvalidThreadStorage);
        }
        if crate::format::NAMES.contains(&name) {
            return crate::format::prepare(name, r, map)?.publish(r, map);
        }
        let prepared = crate::math::compute(name, r, || {
            Ok(self
                .random
                .lock()
                .map_err(|_| crate::DispatchError::MemoryUnavailable)?
                .drand48())
        })?;
        prepared.publish(r, map)
    }
    /// Shared owner: all map views are short and exclusive only during publish.
    /// Conservative generation check prevents stale output writes after remap.
    #[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
    pub(crate) fn invoke_registers(
        &self,
        tid: u32,
        name: &str,
        r: &mut armr_cpu::owned::Registers,
        map: &impl GuestMemoryBroker,
    ) -> Result<(), crate::DispatchError> {
        if !crate::frame_required(name) {
            r.x[0] = self.invoke(tid, name, r.x[..6].try_into().unwrap(), map)?;
            return Ok(());
        }
        let (storage, allocation) = self
            .threads
            .lock()
            .map_err(|_| crate::DispatchError::MemoryUnavailable)?
            .begin_call(tid)?;
        let _lease = Lease(&self.threads, tid);
        let (generation, destinations) = map
            .with_read(|m| {
                validate_thread(m, storage, &allocation)?;
                if r.thread_pointer != storage {
                    return Err(crate::DispatchError::InvalidThreadStorage);
                }
                let destinations = if crate::math::NAMES.contains(&name) {
                    Some(crate::math::Destinations::stage(name, r, m)?)
                } else {
                    None
                };
                Ok((m.generation(), destinations))
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??;
        if crate::format::NAMES.contains(&name) {
            let prepared = crate::format::prepare(name, r, &SharedView { map, generation })?;
            return map
                .with_write(|m| {
                    validate_thread(m, storage, &allocation)?;
                    if generation != m.generation() {
                        return Err(crate::DispatchError::GuestMemory(Errno::FAULT));
                    }
                    prepared.publish(r, m)
                })
                .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
        }
        let prepared = crate::math::compute(name, r, || {
            Ok(self
                .random
                .lock()
                .map_err(|_| crate::DispatchError::MemoryUnavailable)?
                .drand48())
        })?;
        map.with_write(|m| {
            validate_thread(m, storage, &allocation)?;
            destinations
                .as_ref()
                .ok_or(crate::DispatchError::UnknownImport)?
                .check(m)?;
            prepared.publish(r, m)
        })
        .map_err(|_| crate::DispatchError::MemoryUnavailable)?
    }
    fn commit_calendar(
        &self,
        tid: u32,
        name: &str,
        prepared: Result<crate::calendar::Prepared, Errno>,
        map: &mut AddressSpace,
    ) -> Result<crate::Return, crate::DispatchError> {
        let prepared = match prepared {
            Ok(p) => p,
            Err(e) => return Ok(crate::calendar::fail(name, e)),
        };
        match prepared.publish(name, map) {
            crate::calendar::Publication::Complete(result) => Ok(result),
            crate::calendar::Publication::Static(bytes) => {
                let mut heap = self.heap.lock().unwrap_or_else(|p| p.into_inner());
                self.calendar
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .write(
                        tid,
                        &bytes,
                        map,
                        heap.as_mut().ok_or(crate::DispatchError::HeapUnavailable)?,
                    )
            }
        }
    }
    fn release_calendar(&self, tid: u32, map: &mut AddressSpace) -> Result<(), Errno> {
        let mut heap = self.heap.lock().unwrap_or_else(|p| p.into_inner());
        self.calendar
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .release(tid, map, heap.as_mut())
    }
    /// Real thread detach: call after guest key destructors, before releasing
    /// its owning TLS/stack. A cleanup fault is fatal to the session.
    pub fn detach_serial(
        &self,
        tid: u32,
        process_exit: bool,
        map: &mut AddressSpace,
    ) -> Result<(), Errno> {
        let mut threads = self.threads.lock().map_err(|_| Errno::IO)?;
        threads.check_detach(tid, process_exit)?;
        let (storage, key) = threads.receipt(tid)?;
        validate_thread(map, storage, &key).map_err(|_| Errno::FAULT)?;
        self.release_calendar(tid, map)?;
        threads.finish_detach(tid, process_exit)
    }
    /// Shared equivalent; no new invocation can begin while the logical
    /// registry owns detach, and no process-wide lock spans external I/O.
    pub fn detach_thread(
        &self,
        tid: u32,
        process_exit: bool,
        map: &impl GuestMemoryBroker,
    ) -> Result<(), Errno> {
        let mut threads = self.threads.lock().map_err(|_| Errno::IO)?;
        threads.check_detach(tid, process_exit)?;
        let (storage, key) = threads.receipt(tid)?;
        map.with_write(|m| {
            validate_thread(m, storage, &key).map_err(|_| Errno::FAULT)?;
            self.release_calendar(tid, m)
        })
        .map_err(|_| Errno::IO)??;
        threads.finish_detach(tid, process_exit)
    }
    /// Initialize guest errno and TPIDR stack guard using caller-owned, pinned storage.
    pub fn attach_thread_at(&self, addr: u64, map: &impl GuestMemoryBroker) -> Result<u32, Errno> {
        // Match dispatcher lock ordering: thread registry -> guest map.
        let mut t = self.threads.lock().unwrap_or_else(|p| p.into_inner());
        t.prepare_guard()?;
        map.with_write(|m| t.attach_at(addr, m))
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
                validate_thread(m, storage, &allocation)?;
                Ok(m.generation())
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??;
        let result = if crate::assets::NAMES.contains(&name) {
            map.with_write(|m| {
                validate_thread(m, storage, &allocation)?;
                self.asset_import(name, a, m)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::environment::NAMES.contains(&name) {
            map.with_write(|m| {
                validate_thread(m, storage, &allocation)?;
                self.environment_import(name, a, m)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::directories::NAMES.contains(&name) {
            let prepared = if name == "opendir" {
                let path = map
                    .with_read(|m| {
                        validate_thread(m, storage, &allocation)?;
                        Ok(crate::grants::guest_name(m, a[0]))
                    })
                    .map_err(|_| crate::DispatchError::MemoryUnavailable)??;
                Some(self.prepare_directory(path)?)
            } else {
                None
            };
            map.with_write(|m| {
                validate_thread(m, storage, &allocation)?;
                self.directory_import(name, a, m, prepared)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::calendar::NAMES.contains(&name) {
            let staged = map
                .with_read(|m| {
                    validate_thread(m, storage, &allocation)?;
                    Ok(crate::calendar::stage(name, a, m))
                })
                .map_err(|_| crate::DispatchError::MemoryUnavailable)??;
            let prepared = staged.and_then(|input| crate::calendar::compute(name, input));
            map.with_write(|m| {
                validate_thread(m, storage, &allocation)?;
                self.commit_calendar(tid, name, prepared, m)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::mappings::NAMES.contains(&name) {
            let capacity = map
                .with_read(AddressSpace::remaining_bytes)
                .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
            // All file reads occur before taking the exclusive guest map lock.
            let snapshot = self.prepare_mapping(name, a, capacity)?;
            map.with_write(|m| {
                validate_thread(m, storage, &allocation)?;
                self.map_import(name, a, m, snapshot)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::alloc::NAMES.contains(&name) {
            map.with_write(|m| {
                validate_thread(m, storage, &allocation)?;
                self.allocate(name, a, m)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??
        } else if crate::signals::NAMES.contains(&name) {
            // No native I/O, callback or waits in signal metadata operations.
            // Registry-first lock order matches attached thread lifecycle.
            let mut threads = self
                .threads
                .lock()
                .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
            let mut signals = self
                .signals
                .lock()
                .map_err(|_| crate::DispatchError::MemoryUnavailable)?;
            map.with_write(|m| {
                validate_thread(m, storage, &allocation)?;
                Ok(signals.call_mapped(tid, &mut threads, name, a, m))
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
                validate_thread(m, storage, &allocation)?;
                GuestMemory::write(m, storage, &e.0.to_le_bytes())
                    .map_err(|_| crate::DispatchError::InvalidThreadStorage)
            })
            .map_err(|_| crate::DispatchError::MemoryUnavailable)??;
        } else {
            map.with_read(|m| validate_thread(m, storage, &allocation))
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
    /// Low-level shared fixture entry; not a named guest CPU dispatch and
    /// does not publish errno. Runtime callers use `invoke`, which additionally
    /// requires a process-bound thread lease and revalidates it before return.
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
