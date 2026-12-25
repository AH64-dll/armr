//! Portable checked guest mappings; no native pointers, fast mappings or JIT here.
//! Hold a single lock around an entire operation when sharing between workers.
#![forbid(unsafe_code)]
use std::collections::BTreeMap;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Permissions(u8);
impl Permissions {
    pub const NONE: Self = Self(0);
    pub const X: Self = Self(1);
    pub const W: Self = Self(2);
    pub const R: Self = Self(4);
    pub const RX: Self = Self(5);
    pub const RW: Self = Self(6);
    pub fn from_elf(bits: u32) -> Option<Self> {
        if bits <= 7 {
            Some(Self(bits as u8))
        } else {
            None
        }
    }
    fn contains(self, p: Self) -> bool {
        self.0 & p.0 == p.0
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Overflow,
    Limit,
    Exhausted,
    Unmapped,
    Overlap,
    Denied,
    Invalid,
}
struct Region {
    // Only pages owned by the same mmap arena can participate in cross-region copies.
    join: Option<std::sync::Arc<()>>,
    allocation_id: u64,
    protection_generation: u64,
    bytes: Vec<u8>,
    perm: Permissions,
}
pub struct AddressSpace {
    regions: BTreeMap<u64, Region>,
    identity: std::sync::Arc<()>,
    limit: usize,
    mapped: usize,
    generation: u64,
    max_regions: usize,
}
impl AddressSpace {
    /// Both the byte and region limits apply to this address space (not per map).
    pub fn new(limit: usize, max_regions: usize) -> Self {
        Self {
            regions: BTreeMap::new(),
            identity: std::sync::Arc::new(()),
            limit,
            mapped: 0,
            generation: 0,
            max_regions,
        }
    }
    /// The initial single-core JIT supports immutable executable mappings only.
    /// Refuse simultaneous write+execute until explicit code invalidation exists.
    pub fn has_writable_code(&self) -> bool {
        self.regions
            .values()
            .any(|r| r.perm.contains(Permissions::W) && r.perm.contains(Permissions::X))
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn mapped_bytes(&self) -> usize {
        self.mapped
    }
    /// Seed file-backed bytes and zero-fill the rest before publishing permissions.
    pub fn map(
        &mut self,
        base: u64,
        len: usize,
        perm: Permissions,
        seed: &[u8],
    ) -> Result<(), Fault> {
        if len == 0 || seed.len() > len {
            return Err(Fault::Invalid);
        }
        let end = base.checked_add(len as u64).ok_or(Fault::Overflow)?;
        let total = self.mapped.checked_add(len).ok_or(Fault::Overflow)?;
        if self.regions.len() >= self.max_regions || total > self.limit {
            return Err(Fault::Limit);
        }
        if let Some((&prior, r)) = self.regions.range(..=base).next_back() {
            if base - prior < r.bytes.len() as u64 {
                return Err(Fault::Overlap);
            }
        }
        if self.regions.range(base..end).next().is_some() {
            return Err(Fault::Overlap);
        }
        let g = self.generation.checked_add(1).ok_or(Fault::Overflow)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).map_err(|_| Fault::Exhausted)?;
        bytes.extend_from_slice(seed);
        bytes.resize(len, 0);
        self.regions.insert(
            base,
            Region {
                join: None,
                bytes,
                perm,
                allocation_id: g,
                protection_generation: g,
            },
        );
        self.mapped = total;
        self.generation = g;
        Ok(())
    }
    /// Whole-region changes only; partial-page protection is not emulated.
    pub fn protect(&mut self, base: u64, perm: Permissions) -> Result<(), Fault> {
        let region = self.regions.get_mut(&base).ok_or(Fault::Unmapped)?;
        if region.perm != perm {
            self.generation = self.generation.checked_add(1).ok_or(Fault::Overflow)?;
            region.perm = perm;
            region.protection_generation = self.generation;
        }
        Ok(())
    }
    pub fn unmap(&mut self, base: u64) -> Result<(), Fault> {
        let g = self.generation.checked_add(1).ok_or(Fault::Overflow)?;
        let region = self.regions.remove(&base).ok_or(Fault::Unmapped)?;
        self.mapped -= region.bytes.len();
        self.generation = g;
        Ok(())
    }
    fn locate(&self, addr: u64, len: usize, perm: Permissions) -> Result<(u64, usize), Fault> {
        addr.checked_add(len as u64).ok_or(Fault::Overflow)?;
        let (&base, region) = self
            .regions
            .range(..=addr)
            .next_back()
            .ok_or(Fault::Unmapped)?;
        let start = usize::try_from(addr - base).map_err(|_| Fault::Overflow)?;
        if start >= region.bytes.len() || len > region.bytes.len() - start {
            return Err(Fault::Unmapped);
        }
        if !region.perm.contains(perm) {
            return Err(Fault::Denied);
        }
        Ok((base, start))
    }
    /// Per-mapping identity, unique and non-wrapping within this address space.
    /// A same-address remap always has a fresh ID; check permissions independently.
    pub fn allocation_id(&self, addr: u64, len: usize) -> Result<u64, Fault> {
        if len == 0 {
            return Err(Fault::Invalid);
        }
        let (base, _) = self.locate(addr, len, Permissions::NONE)?;
        Ok(self.regions[&base].allocation_id)
    }
    /// Byte ranges may span adjacent live pages of the same explicit mmap
    /// arena. Ordinary independent heap allocations/ELF regions remain isolated.
    fn extent(&self, at: u64, perm: Permissions) -> Result<(u64, usize, usize), Fault> {
        let (base, off) = self.locate(at, 1, perm)?;
        Ok((base, off, self.regions[&base].bytes.len() - off))
    }
    fn check_span(&self, addr: u64, len: usize, p: Permissions) -> Result<(), Fault> {
        if len == 0 {
            return Ok(());
        }
        addr.checked_add(len as u64).ok_or(Fault::Overflow)?;
        let (base, _, chunk) = self.extent(addr, p)?;
        if chunk >= len {
            return Ok(());
        }
        let join = self.regions[&base].join.as_ref().ok_or(Fault::Unmapped)?;
        let mut used = chunk;
        while used < len {
            let (next, _, n) = self.extent(addr + used as u64, p)?;
            if !self.regions[&next]
                .join
                .as_ref()
                .is_some_and(|id| std::sync::Arc::ptr_eq(id, join))
            {
                return Err(Fault::Unmapped);
            }
            used += n.min(len - used);
        }
        Ok(())
    }
    /// Preflight the entire request before touching any caller or guest bytes.
    pub fn check_read(&self, addr: u64, len: usize) -> Result<(), Fault> {
        self.check_span(addr, len, Permissions::R)
    }
    pub fn check_write(&self, addr: u64, len: usize) -> Result<(), Fault> {
        self.check_span(addr, len, Permissions::W)
    }
    pub fn read(&self, addr: u64, out: &mut [u8]) -> Result<(), Fault> {
        if out.is_empty() {
            return Ok(());
        }
        if let Ok((base, off)) = self.locate(addr, out.len(), Permissions::R) {
            out.copy_from_slice(&self.regions[&base].bytes[off..off + out.len()]);
            return Ok(());
        }
        self.check_read(addr, out.len())?;
        let mut pos = 0;
        while pos < out.len() {
            let (base, off, available) = self.extent(addr + pos as u64, Permissions::R)?;
            let n = available.min(out.len() - pos);
            out[pos..pos + n].copy_from_slice(&self.regions[&base].bytes[off..off + n]);
            pos += n;
        }
        Ok(())
    }
    pub fn instruction(&self, pc: u64) -> Result<u32, Fault> {
        if pc & 3 != 0 {
            return Err(Fault::Invalid);
        }
        let (base, off) = self.locate(pc, 4, Permissions::X)?;
        Ok(u32::from_le_bytes(
            self.regions[&base].bytes[off..off + 4].try_into().unwrap(),
        ))
    }
    pub fn write(&mut self, addr: u64, data: &[u8]) -> Result<(), Fault> {
        if data.is_empty() {
            return Ok(());
        }
        if let Ok((base, off)) = self.locate(addr, data.len(), Permissions::W) {
            self.regions.get_mut(&base).unwrap().bytes[off..off + data.len()].copy_from_slice(data);
            return Ok(());
        }
        self.check_write(addr, data.len())?;
        let mut pos = 0;
        while pos < data.len() {
            let (base, off, available) = self.extent(addr + pos as u64, Permissions::W)?;
            let n = available.min(data.len() - pos);
            self.regions.get_mut(&base).unwrap().bytes[off..off + n]
                .copy_from_slice(&data[pos..pos + n]);
            pos += n;
        }
        Ok(())
    }
    /// Checked CAS substrate for native exclusive callbacks. Dynarmic's monitor
    /// still owns reservations. A mismatched value is not a guest fault.
    pub fn compare_exchange(
        &mut self,
        addr: u64,
        expected: &[u8],
        new: &[u8],
    ) -> Result<bool, Fault> {
        let n = expected.len();
        if n != new.len() || !matches!(n, 1 | 2 | 4 | 8 | 16) || addr % n as u64 != 0 {
            return Err(Fault::Invalid);
        }
        let (base, off) = self.locate(addr, n, Permissions::RW)?;
        let mem = &mut self.regions.get_mut(&base).unwrap().bytes[off..off + n];
        if mem != expected {
            return Ok(false);
        }
        mem.copy_from_slice(new);
        Ok(true)
    }
}
#[cfg(test)]
mod tests;

pub mod heap;

impl AddressSpace {
    // Whole-region realloc changes the allocation identity, even at the same address.
    fn resize_rw(&mut self, addr: u64, len: usize) -> Result<u64, Fault> {
        if len == 0 {
            return Err(Fault::Invalid);
        }
        let old = self.regions.get(&addr).ok_or(Fault::Unmapped)?;
        if old.perm != Permissions::RW {
            return Err(Fault::Denied);
        }
        let old_len = old.bytes.len();
        let end = addr.checked_add(len as u64).ok_or(Fault::Overflow)?;
        let total = (self.mapped - old_len)
            .checked_add(len)
            .ok_or(Fault::Overflow)?;
        if total > self.limit {
            return Err(Fault::Limit);
        }
        use std::ops::Bound::{Excluded, Unbounded};
        if let Some((&after, _)) = self.regions.range((Excluded(addr), Unbounded)).next() {
            if after < end {
                return Err(Fault::Overlap);
            }
        }
        let g = self.generation.checked_add(1).ok_or(Fault::Overflow)?;
        let r = self.regions.get_mut(&addr).unwrap();
        if len > old_len {
            r.bytes
                .try_reserve_exact(len - old_len)
                .map_err(|_| Fault::Exhausted)?;
        }
        r.bytes.resize(len, 0);
        r.allocation_id = g;
        r.protection_generation = g;
        self.generation = g;
        self.mapped = total;
        Ok(g)
    }
}

pub mod stack;
impl AddressSpace {
    /// Whole range must belong to one mapping. Does not grant memory access.
    pub fn permissions(&self, addr: u64, len: usize) -> Result<Permissions, Fault> {
        let (base, _) = self.locate(addr, len, Permissions::NONE)?;
        Ok(self.regions[&base].perm)
    }
}

pub mod broker;

pub mod batch;

pub mod pages;

/// Unforgeable identity of a specific guest allocation in a specific address
/// space. Moving the map preserves identity; address reuse never does.
#[derive(Clone)]
pub struct MappingKey {
    owner: std::sync::Arc<()>,
    id: u64,
}
impl MappingKey {
    /// Identify the owning address space, even after this particular mapping
    /// is released. This does not grant access to any live allocation.
    pub fn belongs_to(&self, mem: &AddressSpace) -> bool {
        std::sync::Arc::ptr_eq(&self.owner, &mem.identity)
    }
    pub fn matches(&self, mem: &AddressSpace, addr: u64, len: usize) -> bool {
        self.belongs_to(mem) && mem.allocation_id(addr, len) == Ok(self.id)
    }
}
impl AddressSpace {
    pub fn mapping_key(&self, addr: u64, len: usize) -> Result<MappingKey, Fault> {
        Ok(MappingKey {
            owner: self.identity.clone(),
            id: self.allocation_id(addr, len)?,
        })
    }
}

/// A code-origin receipt, distinct from an ordinary allocation identity.
/// Only a freshly published executable allocation can issue one. Any actual
/// in-place permission transition permanently revokes that origin; toggling
/// back to RX cannot reauthorize changed bytes. Unrelated mappings do not revoke.
#[derive(Clone)]
pub struct ExecutableKey(MappingKey);
impl ExecutableKey {
    pub fn matches(&self, mem: &AddressSpace, addr: u64, len: usize) -> bool {
        self.0.matches(mem, addr, len) && mem.pristine_executable(addr, len).is_ok()
    }
}
impl AddressSpace {
    fn pristine_executable(&self, addr: u64, len: usize) -> Result<(), Fault> {
        if len == 0 {
            return Err(Fault::Invalid);
        }
        let (base, _) = self.locate(addr, len, Permissions::X)?;
        let region = &self.regions[&base];
        if !matches!(region.perm, Permissions::X | Permissions::RX)
            || region.protection_generation != region.allocation_id
        {
            return Err(Fault::Denied);
        }
        Ok(())
    }
    pub fn executable_key(&self, addr: u64, len: usize) -> Result<ExecutableKey, Fault> {
        self.pristine_executable(addr, len)?;
        Ok(ExecutableKey(self.mapping_key(addr, len)?))
    }
}
