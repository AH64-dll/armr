//! Scoped static, initial-exec ARM64 ELF TLS for a fully known module graph.
//! No dynamic TLS vector is fabricated: later dlopen TLS, GD/LD/TLSDESC are
//! explicitly rejected by the ordinary linker. Positive offsets follow the
//! existing 64-byte ARMR Bionic prefix (errno + stack guard); no overlap.
use super::*;
use std::collections::BTreeMap;
pub const BIONIC_PREFIX: usize = 64;
const MAX_STATIC_BYTES: usize = 4 << 20;
#[derive(Debug, Clone)]
pub struct StaticTls {
    bytes: Vec<u8>,
    alignment: u64,
    offsets: BTreeMap<String, (u64, u64, u64)>,
}
#[derive(Debug, Clone, Copy)]
pub(crate) struct TlsTarget {
    pub addr: u64,
    pub first: u64,
    pub end: u64,
}
fn aligned(n: u64, alignment: u64) -> Result<u64> {
    Ok(add(n, alignment - 1)? & !(alignment - 1))
}
impl StaticTls {
    pub(crate) fn from_plans(plans: &[(&str, LoadPlan<'_>)]) -> Result<Self> {
        let mut this = Self {
            bytes: vec![0; BIONIC_PREFIX],
            alignment: 16,
            offsets: BTreeMap::new(),
        };
        for (name, p) in plans {
            let Some(t) = p.tls() else { continue };
            let first = aligned(this.bytes.len() as u64, t.alignment)?;
            let end = add(first, t.memory_size)?;
            if end > MAX_STATIC_BYTES as u64 {
                return Err(Error::Limit);
            }
            // Only explicitly admitted file bytes initialize each thread.
            this.bytes
                .try_reserve_exact(end as usize - this.bytes.len())
                .map_err(|_| Error::Limit)?;
            this.bytes.resize(end as usize, 0);
            this.bytes[first as usize..first as usize + t.initialized.len()]
                .copy_from_slice(t.initialized);
            this.alignment = this.alignment.max(t.alignment);
            let id = this.offsets.len() as u64 + 1;
            this.offsets.insert((*name).to_owned(), (first, end, id));
        }
        Ok(this)
    }
    /// TLS templates can contain ordinary ELF relocations (e.g. an initial
    /// thread-local pointer to a global object). Copy the relocated PT_TLS
    /// initialized image, not stale original bytes, after complete linking.
    pub(crate) fn refresh(
        &mut self,
        name: &str,
        p: &LoadPlan<'_>,
        linked: &LinkedImage<'_>,
    ) -> Result<()> {
        let Some(t) = p.tls() else { return Ok(()) };
        let offset = self.module_offset(name).ok_or(Error::Program)? as usize;
        if !t.initialized.is_empty() {
            linked.read(
                add(p.load_bias(), t.virtual_address)?,
                &mut self.bytes[offset..offset + t.initialized.len()],
                READ,
            )?;
        }
        Ok(())
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn alignment(&self) -> u64 {
        self.alignment
    }
    pub fn module_offset(&self, name: &str) -> Option<u64> {
        self.offsets.get(name).map(|r| r.0)
    }
    #[cfg(feature = "mapped-memory")]
    pub(crate) fn module_info(&self, name: &str) -> Option<(u64, u64)> {
        self.offsets.get(name).map(|&(first, _, id)| (id, first))
    }
    pub fn requires_copy(&self) -> bool {
        !self.offsets.is_empty()
    }
    pub(crate) fn target(&self, name: &str, off: u64) -> Option<TlsTarget> {
        let &(first, end, _) = self.offsets.get(name)?;
        let addr = first.checked_add(off).filter(|&a| a < end)?;
        Some(TlsTarget { addr, first, end })
    }
}
#[cfg(feature = "mapped-memory")]
impl StaticTls {
    pub fn map(
        &self,
        mem: &mut armr_memory::AddressSpace,
        tp: u64,
    ) -> std::result::Result<armr_memory::MappingKey, armr_memory::Fault> {
        use armr_memory::{Fault, Permissions};
        if tp == 0 || tp % self.alignment != 0 {
            return Err(Fault::Invalid);
        }
        mem.map(tp, self.bytes.len(), Permissions::RW, &self.bytes)?;
        mem.mapping_key(tp, self.bytes.len())
    }
}
