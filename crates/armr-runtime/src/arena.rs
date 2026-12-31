//! Native backing for a single stable guest arena. The heap lock excludes
//! mutation and page replacement during checked transfers. Direct Dynarmic
//! entries are published only for committed pages and never moved.
use std::{
    ops::Range,
    sync::atomic::{AtomicPtr, Ordering},
};
#[cfg(windows)]
use windows_sys::Win32::System::Memory::*;
pub const PAGE: usize = 4096;
pub struct Arena {
    ptr: *mut u8,
    live: Vec<bool>,
    committed: usize,
    direct: Vec<AtomicPtr<u8>>,
    base_page: usize,
    bits: usize,
    file_views: bool,
}
// SAFETY: the arena owns the reservation. Shared operations only read
// storage or publish atomic table entries. Replacing or modifying backing
// needs the exclusive heap lock. The native session outlives no arena.
unsafe impl Send for Arena {}
unsafe impl Sync for Arena {}

fn pages(r: &Range<usize>) -> Range<usize> {
    r.start / PAGE..r.end.div_ceil(PAGE)
}
impl Arena {
    pub fn new(size: usize) -> Option<Self> {
        let bytes = size.checked_next_multiple_of(PAGE)?;
        if bytes == 0 || bytes > isize::MAX as usize {
            return None;
        }
        let mut live = Vec::new();
        live.try_reserve_exact(bytes / PAGE).ok()?;
        live.resize(bytes / PAGE, false);
        // SAFETY: anonymous address space, no fixed address, checked length.
        #[cfg(unix)]
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                bytes,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                -1,
                0,
            )
        };
        #[cfg(unix)]
        if ptr == libc::MAP_FAILED {
            return None;
        }
        #[cfg(windows)]
        let ptr = unsafe { VirtualAlloc(std::ptr::null(), bytes, MEM_RESERVE, PAGE_NOACCESS) };
        if ptr.is_null() {
            return None;
        }
        Some(Self {
            ptr: ptr.cast(),
            live,
            committed: 0,
            direct: Vec::new(),
            base_page: 0,
            bits: 0,
            file_views: false,
        })
    }
    pub fn committed(&self) -> usize {
        self.committed
    }
    /// Only these pages could need publication in a new, all-null JIT table.
    pub fn committed_pages(&self) -> impl Iterator<Item = usize> + '_ {
        let live = if self.committed == 0 {
            &[]
        } else {
            &self.live[..]
        };
        live.iter().enumerate().filter_map(|(p, &v)| v.then_some(p))
    }
    fn valid(&self, r: &Range<usize>) -> bool {
        r.start <= r.end && r.end <= self.live.len() * PAGE
    }
    pub fn backed(&self, r: Range<usize>) -> bool {
        self.valid(&r) && (r.is_empty() || self.live[pages(&r)].iter().all(|v| *v))
    }
    pub fn publish(&self, p: usize, writable: bool) {
        if self.bits != 0 {
            self.direct[self.base_page + p].store(
                if writable && self.live[p] {
                    self.ptr.wrapping_add(p * PAGE)
                } else {
                    std::ptr::null_mut()
                },
                Ordering::Release,
            )
        }
    }
    pub fn commit(&mut self, r: Range<usize>) -> bool {
        if !self.valid(&r) {
            return false;
        }
        if r.is_empty() || self.backed(r.clone()) {
            return true;
        }
        let range = pages(&r);
        let addr = self.ptr.wrapping_add(range.start * PAGE).cast();
        let bytes = range.len() * PAGE;
        // SAFETY: page-rounded subrange of this reservation, exclusive lock.
        #[cfg(unix)]
        if unsafe { libc::mprotect(addr, bytes, libc::PROT_READ | libc::PROT_WRITE) } != 0 {
            return false;
        }
        #[cfg(windows)]
        if unsafe { VirtualAlloc(addr, bytes, MEM_COMMIT, PAGE_READWRITE) }.is_null() {
            return false;
        }
        for p in range {
            if !self.live[p] {
                self.committed += PAGE;
                self.live[p] = true;
            }
        }
        true
    }
    pub fn discard(&mut self, r: Range<usize>) -> bool {
        if !self.valid(&r) || r.start % PAGE != 0 || r.end % PAGE != 0 || r.is_empty() {
            return false;
        }
        if self.bits != 0 {
            for p in pages(&r) {
                if self.live[p] {
                    self.publish(p, false);
                    self.zero(p * PAGE..(p + 1) * PAGE);
                }
            }
        } else {
            if !self.live[pages(&r)].iter().any(|v| *v) {
                return true;
            }
            let addr = self.ptr.wrapping_add(r.start).cast();
            // SAFETY: replace only the exact pages in our own reservation.
            // Anonymous replacement also detaches any private file view.
            #[cfg(unix)]
            if unsafe {
                libc::mmap(
                    addr,
                    r.len(),
                    libc::PROT_NONE,
                    libc::MAP_FIXED | libc::MAP_ANONYMOUS | libc::MAP_PRIVATE | libc::MAP_NORESERVE,
                    -1,
                    0,
                )
            } == libc::MAP_FAILED
            {
                return false;
            }
            #[cfg(windows)]
            if unsafe { VirtualFree(addr, r.len(), MEM_DECOMMIT) } == 0 {
                return false;
            }
        }
        for p in pages(&r) {
            if self.live[p] {
                self.committed -= PAGE;
                self.live[p] = false;
            }
        }
        true
    }
    #[cfg(unix)]
    pub fn map_file(&mut self, r: Range<usize>, offset: u64, fd: i32) -> bool {
        if self.bits != 0
            || !self.backed(r.clone())
            || r.is_empty()
            || r.start % PAGE != 0
            || r.end % PAGE != 0
            || offset > i64::MAX as u64
            || offset % PAGE as u64 != 0
        {
            return false;
        }
        // SAFETY: trusted descriptor for immutable package data and a checked,
        // page-aligned subrange of this arena, no published JIT pointers.
        unsafe {
            if libc::sysconf(libc::_SC_PAGESIZE) != PAGE as i64 {
                return false;
            }
            let addr = self.ptr.add(r.start).cast();
            if libc::mmap(
                addr,
                r.len(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_FIXED | libc::MAP_PRIVATE,
                fd,
                offset as i64,
            ) == libc::MAP_FAILED
            {
                return false;
            }
        }
        self.file_views = true;
        true
    }
    #[cfg(windows)]
    pub fn map_file(&mut self, _: Range<usize>, _: u64, _: i32) -> bool {
        false
    }
    pub fn zero(&mut self, r: Range<usize>) -> bool {
        if !self.backed(r.clone()) {
            return false;
        }
        // SAFETY: live bytes under the heap write lock.
        unsafe { self.ptr.add(r.start).write_bytes(0, r.len()) }
        true
    }
    pub fn read(&self, start: usize, dst: &mut [u8]) -> bool {
        let Some(end) = start.checked_add(dst.len()) else {
            return false;
        };
        if !self.backed(start..end) {
            return false;
        }
        // SAFETY: checked backing and exclusive destination.
        unsafe { std::ptr::copy(self.ptr.add(start), dst.as_mut_ptr(), dst.len()) }
        true
    }
    pub fn write(&mut self, start: usize, src: &[u8]) -> bool {
        let Some(end) = start.checked_add(src.len()) else {
            return false;
        };
        if !self.backed(start..end) {
            return false;
        }
        // SAFETY: checked backing and exclusive heap access.
        unsafe { std::ptr::copy(src.as_ptr(), self.ptr.add(start), src.len()) }
        true
    }
    pub fn copy(&mut self, to: usize, from: usize, len: usize) -> bool {
        if !self.backed(to..to.saturating_add(len)) || !self.backed(from..from.saturating_add(len))
        {
            return false;
        }
        // SAFETY: both ranges backed, overlap allowed.
        unsafe { std::ptr::copy(self.ptr.add(from), self.ptr.add(to), len) }
        true
    }
    pub fn build(&mut self, base: u64, bits: usize) -> bool {
        if self.bits != 0 {
            return self.bits == bits;
        }
        if self.file_views
            || !(12..=36).contains(&bits)
            || base % PAGE as u64 != 0
            || base.saturating_add((self.live.len() * PAGE) as u64) > 1u64 << bits
        {
            return false;
        }
        let count = 1usize << (bits - 12);
        if self.direct.try_reserve_exact(count).is_err() {
            return false;
        }
        self.direct.resize_with(count, AtomicPtr::default);
        self.base_page = base as usize / PAGE;
        self.bits = bits;
        true
    }
    pub fn table(&self) -> (usize, usize) {
        if self.bits == 0 {
            (0, 0)
        } else {
            (self.direct.as_ptr() as usize, self.bits)
        }
    }
}
impl Drop for Arena {
    fn drop(&mut self) {
        // SAFETY: original exclusive reservation, no callers remain.
        unsafe {
            #[cfg(unix)]
            libc::munmap(self.ptr.cast(), self.live.len() * PAGE);
            #[cfg(windows)]
            VirtualFree(self.ptr.cast(), 0, MEM_RELEASE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heap::{Heap, Kind};

    #[test]
    fn direct_slot_follows_subpage_permissions_and_mapping_lifetime() {
        let heap = Heap::new(0x10000, 2 * PAGE, [0; 3]).unwrap();
        let mut state = heap.write();
        let a = state.alloc(4096, 4096, Kind::Mapping(3), 0);
        assert_eq!(a, 0x10000);
        assert!(state.build_table(20));
        let present = |arena: &Arena| !arena.direct[16].load(Ordering::Acquire).is_null();
        assert!(present(&state.arena));
        state.protect(a + 8, 1, 1, false).unwrap();
        assert!(!present(&state.arena));
        state.protect(a + 8, 1, 3, false).unwrap();
        assert!(present(&state.arena));
        state.unmap(a, PAGE, false).unwrap();
        assert!(!present(&state.arena));
    }
}
