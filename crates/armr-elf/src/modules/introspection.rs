//! Root-first guest ELF metadata, including only explicitly owned initialization work. No host pointer is exposed.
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
    executable: Vec<(u64, u64)>,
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
            executable: plan
                .segments()
                .iter()
                .filter(|s| s.flags & crate::EXECUTE != 0 && s.flags & crate::WRITE == 0)
                .map(|s| (s.guest_start, s.guest_start + s.memory_size))
                .collect(),
            size,
        })
    }
    pub(super) fn validate_code(&self, mem: &AddressSpace) -> Result<(), OpenError> {
        for &(start, end) in &self.executable {
            let len = usize::try_from(end - start).map_err(|_| OpenError::Limit)?;
            mem.executable_key(start, len)
                .map_err(|_| OpenError::Stale)?;
        }
        Ok(())
    }
    fn row(&self, adds: u64, tls: Option<(u64, u64)>) -> [u8; PHDR_INFO_SIZE] {
        let mut a = [0; PHDR_INFO_SIZE];
        a[..8].copy_from_slice(&self.bias.to_le_bytes());
        a[8..16].copy_from_slice(&self.name.to_le_bytes());
        a[16..24].copy_from_slice(&self.phdr.to_le_bytes());
        a[24..26].copy_from_slice(&self.count.to_le_bytes());
        a[32..40].copy_from_slice(&adds.to_le_bytes());
        if let Some((id, addr)) = tls {
            a[48..56].copy_from_slice(&id.to_le_bytes());
            a[56..64].copy_from_slice(&addr.to_le_bytes());
        }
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
    tls: Option<(u64, usize, MappingKey)>,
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
        if out == 0
            || out & 7 != 0
            || !row.metadata.matches(mem, row.at, row.size)
            || self.tls.as_ref().is_some_and(|(tp, len, key)| {
                !key.matches(mem, *tp, *len) || mem.check_read(*tp, *len).is_err()
            })
        {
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
        self.phdr_snapshot_for(None, None, mem)
    }
    fn verify_scope(&self, mem: &AddressSpace, pending: Option<u64>) -> Result<(), OpenError> {
        self.validate(mem)?;
        if let Some(token) = pending {
            self.validate_pending(token, mem)?
        }
        Ok(())
    }
    fn all_visible(&self, pending: Option<u64>) -> impl Iterator<Item = &super::Record> {
        self.visible_records(pending)
    }
    pub(in crate::modules) fn phdr_snapshot_for(
        &self,
        pending: Option<u64>,
        tp: Option<u64>,
        mem: &AddressSpace,
    ) -> Result<PhdrSnapshot, OpenError> {
        self.verify_scope(mem, pending)?;
        let root = self
            .root
            .as_deref()
            .or_else(|| pending.and_then(|t| self.startup_root(t)))
            .ok_or(OpenError::NotInitialized)?;
        let tls = if let Some(tp) = tp {
            let len = self
                .tls_for(pending)
                .ok_or(OpenError::NotInitialized)?
                .bytes()
                .len();
            mem.check_read(tp, len)?;
            Some((tp, len, mem.mapping_key(tp, len)?))
        } else {
            None
        };
        let mut rows = Vec::new();
        let adds = self.all_visible(pending).count() as u64;
        for r in self
            .all_visible(pending)
            .filter(|r| r.name == root)
            .chain(self.all_visible(pending).filter(|r| r.name != root))
        {
            let info = &r.info;
            let tls = tp.and_then(|base| {
                let (id, offset) = self.tls_for(pending)?.module_info(&r.name)?;
                Some((id, base.checked_add(offset)?))
            });
            rows.push(Row {
                bytes: info.row(adds, tls),
                metadata: mem.mapping_key(info.name, info.size)?,
                at: info.name,
                size: info.size,
            });
        }
        Ok(PhdrSnapshot { rows, tls })
    }
    /// Android LP64 four-pointer Dl_info. The baseline does not return the
    /// nearest symbol. An unknown image returns zero and clears all four words.
    /// A module span may contain a hole: success here does not grant access.
    pub fn dladdr(&self, mem: &mut AddressSpace, pc: u64, out: u64) -> Result<bool, OpenError> {
        self.dladdr_for(None, mem, pc, out)
    }
    pub(in crate::modules) fn dladdr_for(
        &self,
        pending: Option<u64>,
        mem: &mut AddressSpace,
        pc: u64,
        out: u64,
    ) -> Result<bool, OpenError> {
        if out == 0 || out & 7 != 0 {
            return Err(OpenError::Map(Fault::Invalid));
        }
        self.verify_scope(mem, pending)?;
        let mut data = [0; 32];
        let f = self
            .all_visible(pending)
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

impl Registry {
    pub(in crate::modules) fn code_map_for(
        &self,
        pending: Option<u64>,
        mem: &AddressSpace,
    ) -> Result<crate::modules::catalog::CodeMap, OpenError> {
        self.verify_scope(mem, pending)?;
        crate::modules::catalog::CodeMap::from_ranges(
            mem,
            self.all_visible(pending)
                .flat_map(|m| m.info.executable.iter().copied()),
        )
        .map_err(Into::into)
    }
    pub(in crate::modules) fn callback_for(
        &self,
        pending: Option<u64>,
        mem: &AddressSpace,
        pc: u64,
    ) -> Result<bool, OpenError> {
        self.verify_scope(mem, pending)?;
        let Some(end) = pc.checked_add(4) else {
            return Ok(false);
        };
        Ok(pc & 3 == 0
            && self
                .all_visible(pending)
                .any(|r| r.info.executable.iter().any(|&(a, b)| a <= pc && end <= b))
            && mem.executable_key(pc, 4).is_ok()
            && mem.instruction(pc).is_ok())
    }
}
