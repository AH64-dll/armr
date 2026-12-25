//! Immutable Android ARM64 callable import cells. The guest may execute only
//! registered SVC/RET cells as named host calls. A direct SVC elsewhere with
//! the same immediate is not an authorized named import.
use crate::{ClockSource, DispatchError, Services, IMPORTS};
use armr_memory::{AddressSpace, Fault, MappingKey, Permissions};
use std::collections::BTreeMap;
use std::sync::RwLock;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidBase,
    Duplicate,
    UnknownName,
    Empty,
    WrongSite,
    AlreadyMapped,
    Unavailable,
    Memory(Fault),
    Dispatch(DispatchError),
}
pub struct ImportBuilder {
    base: u64,
    names: Vec<String>,
    index: BTreeMap<String, usize>,
}
impl ImportBuilder {
    pub fn new(base: u64) -> Result<Self, Error> {
        if base == 0 || base % 8 != 0 || base.checked_add(65535 * 8).is_none() {
            return Err(Error::InvalidBase);
        }
        Ok(Self {
            base,
            names: Vec::new(),
            index: BTreeMap::new(),
        })
    }
    pub fn register(&mut self, name: &str) -> Result<u64, Error> {
        if !IMPORTS.contains(&name) {
            return Err(Error::UnknownName);
        }
        if self.index.contains_key(name) {
            return Err(Error::Duplicate);
        }
        let i = self.names.len();
        self.names.push(name.to_string());
        self.index.insert(name.to_string(), i);
        Ok(self.base + 8 * i as u64)
    }
    pub fn seal(self) -> Result<Imports, Error> {
        if self.names.is_empty() {
            return Err(Error::Empty);
        }
        let bytes = self
            .names
            .iter()
            .enumerate()
            .flat_map(|(i, _)| {
                let svc = 0xd4000001u32 | ((i as u32 + 1) << 5);
                [svc.to_le_bytes(), 0xd65f03c0u32.to_le_bytes()].concat()
            })
            .collect();
        Ok(Imports {
            base: self.base,
            index: self.index,
            names: self.names,
            bytes,
            installed: RwLock::new(None),
        })
    }
}
pub struct Imports {
    base: u64,
    names: Vec<String>,
    index: BTreeMap<String, usize>,
    bytes: Vec<u8>,
    // One table is one session installation, never interchangeable with another
    // address space or a byte-identical reused allocation.
    installed: RwLock<Option<MappingKey>>,
}
impl Imports {
    pub fn resolve(&self, name: &[u8]) -> Option<u64> {
        self.index
            .get(std::str::from_utf8(name).ok()?)
            .map(|i| self.base + 8 * (*i as u64))
    }
    /// Install once into the authoritative session address space. A failed
    /// map may be retried; replacing an existing receipt is not supported.
    pub fn map(&self, memory: &mut AddressSpace) -> Result<(), Error> {
        let mut installed = self.installed.write().map_err(|_| Error::Unavailable)?;
        if installed.is_some() {
            return Err(Error::AlreadyMapped);
        }
        memory
            .map(self.base, self.bytes.len(), Permissions::RX, &self.bytes)
            .map_err(Error::Memory)?;
        // The just-created map's base and full length are valid by construction.
        let key = memory
            .mapping_key(self.base, self.bytes.len())
            .map_err(Error::Memory)?;
        *installed = Some(key);
        Ok(())
    }
    /// Require an exact post-SVC PC and live executable cell in the mapped table.
    pub fn name(&self, imm: u32, pc_after: u64, memory: &AddressSpace) -> Result<&str, Error> {
        let i = usize::try_from(imm.checked_sub(1).ok_or(Error::WrongSite)?)
            .map_err(|_| Error::WrongSite)?;
        let name = self.names.get(i).ok_or(Error::WrongSite)?;
        let addr = self.base + 8 * i as u64;
        let installed = self.installed.read().map_err(|_| Error::Unavailable)?;
        if pc_after != addr + 4
            || !installed
                .as_ref()
                .is_some_and(|key| key.matches(memory, self.base, self.bytes.len()))
            || memory.permissions(self.base, self.bytes.len()) != Ok(Permissions::RX)
            || memory.instruction(addr).map_err(Error::Memory)? != (0xd4000001 | (imm << 5))
            || memory.instruction(addr + 4).map_err(Error::Memory)? != 0xd65f03c0
        {
            return Err(Error::WrongSite);
        }
        Ok(name)
    }
    /// Drive a *stopped, serial* CPU's authoritative memory map; do not hold
    /// a process-wide memory mutex around this entry. The session owns the
    /// attached logical thread and pinned allocation, not the guest arguments.
    pub fn dispatch<C: ClockSource>(
        &self,
        imm: u32,
        pc_after: u64,
        args: [u64; 6],
        tid: u32,
        services: &Services<C>,
        memory: &mut AddressSpace,
    ) -> Result<u64, Error> {
        let name = self.name(imm, pc_after, memory)?;
        services
            .invoke_serial(tid, name, args, memory)
            .map_err(Error::Dispatch)
    }
    /// The mutable paused register frame is authoritative for both scalar
    /// and vector results. The exact installed call cell and live TLS still
    /// gate dispatch; no guest argument can select an arbitrary host function.
    #[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
    pub fn dispatch_registers<C: ClockSource>(
        &self,
        imm: u32,
        r: &mut armr_cpu::owned::Registers,
        tid: u32,
        services: &Services<C>,
        memory: &mut AddressSpace,
    ) -> Result<(), Error> {
        let name = self.name(imm, r.pc, memory)?;
        services
            .invoke_registers_serial(tid, name, r, memory)
            .map_err(Error::Dispatch)
    }
    #[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
    pub fn dispatch_registers_shared<C: ClockSource>(
        &self,
        imm: u32,
        r: &mut armr_cpu::owned::Registers,
        tid: u32,
        services: &Services<C>,
        map: &impl armr_memory::broker::GuestMemoryBroker,
    ) -> Result<(), Error> {
        let name = map
            .with_read(|m| self.name(imm, r.pc, m))
            .map_err(|_| Error::Dispatch(DispatchError::MemoryUnavailable))??;
        services
            .invoke_registers(tid, name, r, map)
            .map_err(Error::Dispatch)
    }
    /// Stage A multi-worker host-call path. Validate executable import bytes
    /// under a short read view, then release it before executing any service.
    pub fn dispatch_shared<C: ClockSource>(
        &self,
        imm: u32,
        pc_after: u64,
        args: [u64; 6],
        tid: u32,
        services: &Services<C>,
        map: &impl armr_memory::broker::GuestMemoryBroker,
    ) -> Result<u64, Error> {
        let name = map
            .with_read(|m| self.name(imm, pc_after, m))
            .map_err(|_| Error::Dispatch(DispatchError::MemoryUnavailable))??;
        services
            .invoke(tid, name, args, map)
            .map_err(Error::Dispatch)
    }
}
