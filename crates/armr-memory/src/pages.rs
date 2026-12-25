//! Private anonymous or explicitly supplied snapshot-backed guest pages in a session-reserved bounded VA arena.
//! No fixed overwrite, host filesystem, executable host mapping or host address.
use super::{AddressSpace, Fault, Permissions};
use std::{collections::BTreeMap, sync::Arc};
const PAGE: u64 = 4096;
/// A caller-authorized immutable byte snapshot. No paths, descriptors, implicit
/// file I/O or writeback. `allow_execute` never permits simultaneous W+X.
pub struct FileGrant<'a> {
    pub bytes: &'a [u8],
    pub offset: u64,
    pub allow_execute: bool,
}
struct Backing {
    original: Vec<u8>,
    allow_execute: bool,
}
pub struct AnonymousMappings {
    start: u64,
    end: u64,
    owner: Arc<()>,
    join: Arc<()>,
    live: BTreeMap<u64, u64>,
    backing: BTreeMap<u64, Backing>,
    backing_bytes: usize,
    backing_limit: usize,
}
fn rounded(n: u64) -> Result<u64, Fault> {
    if n == 0 {
        return Err(Fault::Invalid);
    }
    n.checked_add(PAGE - 1)
        .map(|x| x & !(PAGE - 1))
        .ok_or(Fault::Overflow)
}
fn permission(prot: u32) -> Result<Permissions, Fault> {
    if prot > 7 {
        return Err(Fault::Invalid);
    }
    // Linux PROT_READ=1, WRITE=2, EXEC=4; guest ELF permission bits are reversed.
    // Execute implies read on this Android ABI. Never create a writable-executable page.
    if prot & 6 == 6 {
        return Err(Fault::Denied);
    }
    Permissions::from_elf(u32::from(prot & 5 != 0) * 4 + (prot & 2) + u32::from(prot & 4 != 0))
        .ok_or(Fault::Invalid)
}
impl AnonymousMappings {
    pub fn new(mem: &AddressSpace, start: u64, len: u64) -> Result<Self, Fault> {
        if start == 0 || start % PAGE != 0 || len == 0 || len % PAGE != 0 {
            return Err(Fault::Invalid);
        }
        Ok(Self {
            start,
            end: start.checked_add(len).ok_or(Fault::Overflow)?,
            owner: mem.identity.clone(),
            join: Arc::new(()),
            live: BTreeMap::new(),
            backing: BTreeMap::new(),
            backing_bytes: 0,
            backing_limit: mem.limit,
        })
    }
    fn guard(&self, m: &AddressSpace) -> Result<(), Fault> {
        if Arc::ptr_eq(&self.owner, &m.identity) {
            Ok(())
        } else {
            Err(Fault::Unmapped)
        }
    }
    fn checked(&self, start: u64, len: u64) -> Result<u64, Fault> {
        if start % PAGE != 0 || start < self.start {
            return Err(Fault::Invalid);
        }
        let end = start.checked_add(rounded(len)?).ok_or(Fault::Overflow)?;
        if end > self.end {
            return Err(Fault::Unmapped);
        }
        Ok(end)
    }
    // Search the actual address space as well as the logical owner list; an
    // independent allocation is neither overwritten nor considered a free hole.
    fn vacancy(&self, mem: &AddressSpace, mut cursor: u64, len: u64) -> Option<u64> {
        while cursor <= self.end.checked_sub(len)? {
            let end = cursor.checked_add(len)?;
            let overlap = mem.regions.range(..end).next_back().and_then(|(&b, r)| {
                let e = b.checked_add(r.bytes.len() as u64)?;
                (e > cursor).then_some(e)
            });
            if let Some(e) = overlap {
                cursor = e.checked_add(PAGE - 1)? & !(PAGE - 1);
                continue;
            }
            // A session owner deleting our allocations behind our back must not
            // cause stale mapping records to attach to a new, recycled page.
            if let Some((&at, _)) = self.live.range(cursor..end).next_back() {
                cursor = at.checked_add(PAGE)?;
                continue;
            }
            return Some(cursor);
        }
        None
    }
    pub fn map(
        &mut self,
        mem: &mut AddressSpace,
        hint: u64,
        len: u64,
        prot: u32,
    ) -> Result<u64, Fault> {
        self.allocate(mem, hint, len, prot, None)
    }
    /// Captures only the mapped bytes of a caller-provided grant. The final
    /// partial page is padded with zero; wholly beyond-EOF pages are rejected
    /// rather than treating SIGBUS-unimplemented access as real zeroed data.
    pub fn map_private_file(
        &mut self,
        mem: &mut AddressSpace,
        hint: u64,
        len: u64,
        prot: u32,
        grant: FileGrant<'_>,
    ) -> Result<u64, Fault> {
        self.allocate(mem, hint, len, prot, Some(grant))
    }
    fn allocate(
        &mut self,
        mem: &mut AddressSpace,
        hint: u64,
        len: u64,
        prot: u32,
        grant: Option<FileGrant<'_>>,
    ) -> Result<u64, Fault> {
        self.guard(mem)?;
        let p = permission(prot)?;
        let n = rounded(len)?;
        let bytes = usize::try_from(n).map_err(|_| Fault::Limit)?;
        let count = bytes / (PAGE as usize);
        if bytes > mem.remaining_bytes() || count > mem.remaining_regions() {
            return Err(Fault::Limit);
        }
        let file = if let Some(grant) = grant {
            if grant.offset % PAGE != 0 {
                return Err(Fault::Invalid);
            }
            if prot & 4 != 0 && !grant.allow_execute {
                return Err(Fault::Denied);
            }
            let off = usize::try_from(grant.offset).map_err(|_| Fault::Overflow)?;
            let available = grant.bytes.get(off..).ok_or(Fault::Invalid)?;
            if available.is_empty() || n > rounded(available.len() as u64)? {
                return Err(Fault::Invalid);
            }
            let copied = &available[..bytes.min(available.len())];
            if self
                .backing_bytes
                .checked_add(copied.len())
                .is_none_or(|v| v > self.backing_limit)
            {
                return Err(Fault::Limit);
            }
            Some((copied, grant.allow_execute))
        } else {
            None
        };
        let at =
            if hint >= self.start && hint % PAGE == 0 && self.vacancy(mem, hint, n) == Some(hint) {
                hint
            } else {
                self.vacancy(mem, self.start, n).ok_or(Fault::Limit)?
            };
        let end = at.checked_add(n).ok_or(Fault::Overflow)?;
        let mut batch = AddressSpace::new(bytes, count);
        let mut snapshots = BTreeMap::new();
        for a in (at..end).step_by(PAGE as usize) {
            let begin = (a - at) as usize;
            let data = file.as_ref().map_or(&[][..], |(seed, _)| {
                &seed[begin..seed.len().min(begin + PAGE as usize)]
            });
            batch.map(a, PAGE as usize, p, data)?;
            batch.regions.get_mut(&a).unwrap().join = Some(self.join.clone());
            if let Some((_, allow_execute)) = file {
                let mut original = Vec::new();
                original
                    .try_reserve_exact(data.len())
                    .map_err(|_| Fault::Exhausted)?;
                original.extend_from_slice(data);
                snapshots.insert(
                    a,
                    Backing {
                        original,
                        allow_execute,
                    },
                );
            }
        }
        let _ = mem.install_batch(batch)?;
        self.backing.append(&mut snapshots);
        if let Some((data, _)) = file {
            self.backing_bytes += data.len();
        }
        for a in (at..end).step_by(PAGE as usize) {
            self.live.insert(a, mem.allocation_id(a, 1)?);
        }
        Ok(at)
    }
    fn valid(&self, mem: &AddressSpace, a: u64, id: u64) -> Result<(), Fault> {
        if mem.allocation_id(a, 1)? != id {
            return Err(Fault::Unmapped);
        }
        Ok(())
    }
    fn all(&self, mem: &AddressSpace, start: u64, end: u64) -> Result<(), Fault> {
        self.guard(mem)?;
        // Reject giant hole-filled requests before scanning an unbounded VA span.
        if ((end - start) / PAGE) > self.live.len() as u64 {
            return Err(Fault::Unmapped);
        }
        for a in (start..end).step_by(PAGE as usize) {
            self.valid(mem, a, *self.live.get(&a).ok_or(Fault::Unmapped)?)?;
        }
        Ok(())
    }
    pub fn protect(
        &mut self,
        mem: &mut AddressSpace,
        addr: u64,
        len: u64,
        prot: u32,
    ) -> Result<(), Fault> {
        let p = permission(prot)?;
        let end = self.checked(addr, len)?;
        self.all(mem, addr, end)?;
        if prot & 4 != 0 && self.backing.range(addr..end).any(|(_, b)| !b.allow_execute) {
            return Err(Fault::Denied);
        }
        mem.generation
            .checked_add((end - addr) / PAGE)
            .ok_or(Fault::Overflow)?;
        for a in (addr..end).step_by(PAGE as usize) {
            mem.protect(a, p)?;
        }
        Ok(())
    }
    /// Gaps inside the reserved arena are ignored by munmap. A stale mapping
    /// record or wrong arena fails without freeing any earlier pages.
    pub fn unmap(&mut self, mem: &mut AddressSpace, addr: u64, len: u64) -> Result<(), Fault> {
        self.guard(mem)?;
        let end = self.checked(addr, len)?;
        let mut count = 0;
        for (&a, &id) in self.live.range(addr..end) {
            self.valid(mem, a, id)?;
            count += 1;
        }
        mem.generation.checked_add(count).ok_or(Fault::Overflow)?;
        while let Some((&a, _)) = self.live.range(addr..end).next() {
            mem.unmap(a)?;
            self.live.remove(&a);
            if let Some(b) = self.backing.remove(&a) {
                self.backing_bytes -= b.original.len();
            }
        }
        Ok(())
    }
    /// MADV_NORMAL is a validated no-op; DONTNEED zeroes anonymous contents
    /// without turning a protected page writable to the guest.
    pub fn advise(
        &mut self,
        mem: &mut AddressSpace,
        addr: u64,
        len: u64,
        discard: bool,
    ) -> Result<(), Fault> {
        let end = self.checked(addr, len)?;
        self.all(mem, addr, end)?;
        if discard {
            for a in (addr..end).step_by(PAGE as usize) {
                let bytes = &mut mem.regions.get_mut(&a).unwrap().bytes;
                bytes.fill(0);
                if let Some(b) = self.backing.get(&a) {
                    bytes[..b.original.len()].copy_from_slice(&b.original);
                }
            }
        }
        Ok(())
    }
}
