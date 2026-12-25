//! Checked first-fit guest heap. No host pointers, no slab/JIT fast paths.
//! Assign this arena a guest range reserved from modules and other allocators.
//! The session owns the arena and its AddressSpace together.
use super::{AddressSpace, Fault, Permissions};
use std::collections::BTreeMap;
const ALIGN: u64 = 16;
#[derive(Clone, Copy)]
struct Block {
    bytes: usize,
    id: u64,
    pinned: bool,
}
pub struct GuestHeap {
    free: BTreeMap<u64, usize>,
    blocks: BTreeMap<u64, Block>,
    capacity: usize,
    owner: Option<std::sync::Arc<()>>,
}
impl GuestHeap {
    pub fn new(base: u64, capacity: usize) -> Result<Self, Fault> {
        let cap = capacity / 16 * 16;
        if base == 0 || base % 16 != 0 || cap < 16 {
            return Err(Fault::Invalid);
        }
        base.checked_add(cap as u64).ok_or(Fault::Overflow)?;
        Ok(Self {
            free: BTreeMap::from([(base, cap)]),
            blocks: BTreeMap::new(),
            capacity: cap,
            owner: None,
        })
    }
    fn validate_owner(&self, m: &AddressSpace) -> Result<(), Fault> {
        if self
            .owner
            .as_ref()
            .is_some_and(|owner| !std::sync::Arc::ptr_eq(owner, &m.identity))
        {
            return Err(Fault::Unmapped);
        }
        Ok(())
    }
    fn normalized(&self, n: u64) -> Result<usize, Fault> {
        let len = n.max(1).checked_add(15).ok_or(Fault::Overflow)? & !15;
        let len = usize::try_from(len).map_err(|_| Fault::Overflow)?;
        if len > self.capacity {
            return Err(Fault::Limit);
        }
        Ok(len)
    }
    fn insert_free(&mut self, mut start: u64, mut len: usize) {
        if let Some((&left, &n)) = self.free.range(..start).next_back() {
            if left + n as u64 == start {
                self.free.remove(&left);
                start = left;
                len += n;
            }
        }
        let end = start + len as u64;
        if let Some(n) = self.free.remove(&end) {
            len += n;
        }
        self.free.insert(start, len);
    }
    fn allocate(
        &mut self,
        m: &mut AddressSpace,
        n: u64,
        alignment: u64,
        pinned: bool,
    ) -> Result<u64, Fault> {
        self.validate_owner(m)?;
        if alignment < 8 || !alignment.is_power_of_two() {
            return Err(Fault::Invalid);
        }
        let alignment = alignment.max(ALIGN);
        let len = self.normalized(n)?;
        let (begin, extent, addr) = self
            .free
            .iter()
            .find_map(|(&s, &size)| {
                let x = s.checked_add(alignment - 1)? & !(alignment - 1);
                (x.checked_add(len as u64)? <= s + size as u64).then_some((s, size, x))
            })
            .ok_or(Fault::Limit)?;
        m.map(addr, len, Permissions::RW, &[])?;
        let id = m.allocation_id(addr, len)?;
        self.owner.get_or_insert_with(|| m.identity.clone());
        self.free.remove(&begin);
        if addr > begin {
            self.free.insert(begin, (addr - begin) as usize);
        }
        let end = addr + len as u64;
        let prev_end = begin + extent as u64;
        if prev_end > end {
            self.free.insert(end, (prev_end - end) as usize);
        }
        self.blocks.insert(
            addr,
            Block {
                bytes: len,
                id,
                pinned,
            },
        );
        Ok(addr)
    }
    pub fn malloc(&mut self, m: &mut AddressSpace, n: u64) -> Result<u64, Fault> {
        self.allocate(m, n, ALIGN, false)
    }
    pub fn aligned(&mut self, m: &mut AddressSpace, n: u64, alignment: u64) -> Result<u64, Fault> {
        self.allocate(m, n, alignment, false)
    }
    pub fn calloc(&mut self, m: &mut AddressSpace, count: u64, n: u64) -> Result<u64, Fault> {
        self.malloc(m, count.checked_mul(n).ok_or(Fault::Overflow)?)
    }
    /// Pinned first-party runtime storage cannot be freed by the guest API.
    pub fn pin(&mut self, m: &mut AddressSpace, n: u64) -> Result<u64, Fault> {
        self.allocate(m, n, ALIGN, true)
    }
    fn active(&self, m: &AddressSpace, addr: u64, pinned: bool) -> Result<Block, Fault> {
        self.validate_owner(m)?;
        let b = *self.blocks.get(&addr).ok_or(Fault::Unmapped)?;
        if b.pinned != pinned {
            return Err(Fault::Denied);
        }
        if m.allocation_id(addr, b.bytes)? != b.id {
            return Err(Fault::Unmapped);
        }
        Ok(b)
    }
    fn release(&mut self, m: &mut AddressSpace, addr: u64, pinned: bool) -> Result<(), Fault> {
        if addr == 0 {
            return Ok(());
        }
        let b = self.active(m, addr, pinned)?;
        m.unmap(addr)?;
        self.blocks.remove(&addr);
        self.insert_free(addr, b.bytes);
        Ok(())
    }
    pub fn free(&mut self, m: &mut AddressSpace, addr: u64) -> Result<(), Fault> {
        self.release(m, addr, false)
    }
    pub fn unpin(&mut self, m: &mut AddressSpace, addr: u64) -> Result<(), Fault> {
        self.release(m, addr, true)
    }
    pub fn realloc(&mut self, m: &mut AddressSpace, addr: u64, n: u64) -> Result<u64, Fault> {
        if addr == 0 {
            return self.malloc(m, n);
        }
        if n == 0 {
            self.free(m, addr)?;
            return Ok(0);
        }
        let b = self.active(m, addr, false)?;
        let len = self.normalized(n)?;
        if len == b.bytes {
            return Ok(addr);
        }
        let end = addr + b.bytes as u64;
        let next = self.free.get(&end).copied().unwrap_or(0);
        if len < b.bytes || len - b.bytes <= next {
            let id = m.resize_rw(addr, len)?;
            if len < b.bytes {
                self.insert_free(addr + len as u64, b.bytes - len);
            } else {
                self.free.remove(&end);
                if len < b.bytes + next {
                    self.free.insert(addr + len as u64, b.bytes + next - len);
                }
            }
            self.blocks.insert(
                addr,
                Block {
                    bytes: len,
                    id,
                    pinned: false,
                },
            );
            return Ok(addr);
        }
        m.check_read(addr, b.bytes)?;
        let dst = self.malloc(m, n)?;
        // Both mappings fully validated and the caller holds exclusive access to m.
        let moved = (|| {
            let mut buf = [0u8; 4096];
            let mut done = 0;
            while done < b.bytes {
                let k = (b.bytes - done).min(buf.len());
                m.read(addr + done as u64, &mut buf[..k])?;
                m.write(dst + done as u64, &buf[..k])?;
                done += k;
            }
            self.free(m, addr)
        })();
        if let Err(e) = moved {
            self.free(m, dst)?;
            return Err(e);
        }
        Ok(dst)
    }
    /// Host-only transfer from one live, exact, guest-owned malloc block.
    /// Snapshot first and remove the allocation only after the complete checked
    /// read succeeds. No wrong-space, interior, pinned or excessive-size read.
    pub fn take_bytes(
        &mut self,
        m: &mut AddressSpace,
        addr: u64,
        len: usize,
    ) -> Result<Vec<u8>, Fault> {
        if addr == 0 {
            return Err(Fault::Invalid);
        }
        let b = self.active(m, addr, false)?;
        if len > b.bytes {
            return Err(Fault::Limit);
        }
        m.check_read(addr, len)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).map_err(|_| Fault::Exhausted)?;
        bytes.resize(len, 0);
        if len != 0 {
            m.read(addr, &mut bytes)?;
        }
        self.free(m, addr)?;
        Ok(bytes)
    }
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }
}
