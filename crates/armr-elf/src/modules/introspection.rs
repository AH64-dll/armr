//! Root-first, committed-only guest ELF loader metadata. No host pointer is exposed.
//! dladdr names stay valid for the session and callback iteration holds no registry
//! borrow, so the guest can call a loader service again during the callback.
use super::{OpenError, Registry};
use crate::LoadPlan;
use armr_memory::{AddressSpace, Fault, MappingKey, Permissions};
const METADATA_CAP: usize = 4 * 1024 * 1024;
pub const PHDR_INFO_SIZE: usize = 64;
pub(super) struct ModuleInfo {
    base: u64,
    end: u64,
    bias: u64,
    name: u64,
    phdr: u64,
    count: u16,
    pub(super) size: usize,
}
impl ModuleInfo {
    pub(super) fn stage(
        name: &str,
        plan: &LoadPlan<'_>,
        image: &mut AddressSpace,
        retained: &mut usize,
    ) -> Result<Self, OpenError> {
        let headers = plan.program_headers();
        let count = u16::try_from(headers.len() / 56).map_err(|_| OpenError::Limit)?;
        let name_size = (name.len() + 1).next_multiple_of(16);
        let size = name_size + headers.len().next_multiple_of(16);
        *retained = retained
            .checked_add(size)
            .filter(|v| *v <= METADATA_CAP)
            .ok_or(OpenError::Limit)?;
        if size > image.remaining_bytes() {
            return Err(OpenError::Map(Fault::Limit));
        }
        // The loader caps each image at 2GiB on a 4GiB slot. The remaining
        // upper quarter is reserved for this module's immutable metadata.
        let base = plan.guest_base();
        let at = base.checked_add(3u64 << 30).ok_or(OpenError::Limit)?;
        let end = plan
            .segments()
            .last()
            .and_then(|s| s.guest_start.checked_add(s.memory_size))
            .ok_or(OpenError::Limit)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(size)
            .map_err(|_| OpenError::Limit)?;
        bytes.resize(size, 0);
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        bytes[name_size..name_size + headers.len()].copy_from_slice(headers);
        image.map(at, size, Permissions::R, &bytes)?;
        Ok(Self {
            base,
            end,
            bias: plan.load_bias(),
            name: at,
            phdr: at.checked_add(name_size as u64).ok_or(OpenError::Limit)?,
            count,
            size,
        })
    }
    fn row(&self, adds: u64) -> [u8; PHDR_INFO_SIZE] {
        let mut a = [0; PHDR_INFO_SIZE];
        a[..8].copy_from_slice(&self.bias.to_le_bytes());
        a[8..16].copy_from_slice(&self.name.to_le_bytes());
        a[16..24].copy_from_slice(&self.phdr.to_le_bytes());
        a[24..26].copy_from_slice(&self.count.to_le_bytes());
        a[32..40].copy_from_slice(&adds.to_le_bytes());
        a
    }
}
struct Row {
    bytes: [u8; PHDR_INFO_SIZE],
    metadata: MappingKey,
    at: u64,
    size: usize,
}
pub struct PhdrSnapshot {
    rows: Vec<Row>,
}
impl PhdrSnapshot {
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    /// Stage one immutable snapshot row in the caller's owned writable scratch.
    /// Scratch must remain live for the callback. The host drops its map lock
    /// before actually invoking guest code. None signals end of iteration.
    pub fn stage_next(
        &self,
        index: usize,
        mem: &mut AddressSpace,
        out: u64,
        data: u64,
    ) -> Result<Option<[u64; 3]>, OpenError> {
        let Some(row) = self.rows.get(index) else {
            return Ok(None);
        };
        if out == 0 || out & 7 != 0 || !row.metadata.matches(mem, row.at, row.size) {
            return Err(OpenError::Stale);
        }
        mem.write(out, &row.bytes)?;
        Ok(Some([out, PHDR_INFO_SIZE as u64, data]))
    }
    /// Guest callback returns C int, sign-extended to LP64 on early exit.
    pub fn callback_result(x0: u64) -> Option<u64> {
        let v = x0 as i32;
        (v != 0).then_some(v as i64 as u64)
    }
}
impl Registry {
    pub fn phdr_snapshot(&self, mem: &AddressSpace) -> Result<PhdrSnapshot, OpenError> {
        self.validate(mem)?;
        let root = self.root.as_deref().ok_or(OpenError::NotInitialized)?;
        let mut rows = Vec::new();
        let adds = self.records.len() as u64;
        for r in self
            .records
            .iter()
            .filter(|r| r.name == root)
            .chain(self.records.iter().filter(|r| r.name != root))
        {
            let info = &r.info;
            rows.push(Row {
                bytes: info.row(adds),
                metadata: mem.mapping_key(info.name, info.size)?,
                at: info.name,
                size: info.size,
            });
        }
        Ok(PhdrSnapshot { rows })
    }
    /// Android LP64 four-pointer Dl_info. The baseline does not return the
    /// nearest symbol. An unknown image returns zero and clears all four words.
    /// A module span may contain a hole: success here does not grant access.
    pub fn dladdr(&self, mem: &mut AddressSpace, pc: u64, out: u64) -> Result<bool, OpenError> {
        if out == 0 || out & 7 != 0 {
            return Err(OpenError::Map(Fault::Invalid));
        }
        self.validate(mem)?;
        let mut data = [0; 32];
        let f = self
            .records
            .iter()
            .map(|r| &r.info)
            .find(|x| x.base <= pc && pc < x.end);
        if let Some(m) = f {
            data[..8].copy_from_slice(&m.name.to_le_bytes());
            data[8..16].copy_from_slice(&m.bias.to_le_bytes());
        }
        mem.write(out, &data)?;
        Ok(f.is_some())
    }
}
