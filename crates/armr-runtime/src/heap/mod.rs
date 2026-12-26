//! Checked guest heap. Offsets are relative to one reserved host arena.
//! Metadata changes and transfers share a lock so a validation cannot race
//! a free, protection change, or page replacement.
mod free;
mod watch;
use crate::abi::arena::{Arena, PAGE};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ops::Range,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        RwLock, RwLockReadGuard, RwLockWriteGuard,
    },
};
pub(crate) use watch::Origin;
type Span = Range<usize>;
type Result<T> = std::result::Result<T, &'static str>;
pub static FIDELITY: AtomicBool = AtomicBool::new(true);
pub static GENERATIONS: AtomicU64 = AtomicU64::new(0);
static NEXT: AtomicU64 = AtomicU64::new(1);
const READ: u8 = 1;
const WRITE: u8 = 2;
const RW: u8 = READ | WRITE;
const LIMIT: usize = 16 << 20;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Zero,
    Pinned,
    Mapping(u8),
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Cache {
    owner: u64,
    generation: u64,
    start: usize,
    end: usize,
    write: u64,
}
struct Block {
    end: usize,
    kind: Kind,
}
pub enum WritePolicy {
    Checked,
    CommittedOnly,
    AddressSpace,
}
pub struct Heap {
    pub base: u64,
    pub size: usize,
    state: RwLock<State>,
}
pub struct State {
    base: u64,
    size: usize,
    id: u64,
    pub generation: u64,
    pub arena: Arena,
    pub free: free::Free,
    blocks: BTreeMap<usize, Block>,
    pub allocated: usize,
    delayed: VecDeque<Span>,
    held: usize,
    // Only restrictions need entries. Default access is read-write.
    restricted: BTreeMap<usize, (usize, u8)>,
    executable: BTreeSet<usize>,
    pub failure: Option<[u64; 10]>,
    pub inject: Option<usize>,
    pub watches: watch::Watches,
}
impl Heap {
    pub fn new(base: u64, size: usize, watch: [usize; 3]) -> Option<Self> {
        let size = size & !15;
        let [block, off, len] = watch;
        if base == 0
            || base % 16 != 0
            || size == 0
            || base.checked_add(size as u64).is_none()
            || (watch != [0; 3] && (len == 0 || len > 8 || off > block || len > block - off))
        {
            return None;
        }
        let mut free = free::Free::default();
        free.recycle(0..size);
        Some(Self {
            base,
            size,
            state: RwLock::new(State {
                base,
                size,
                id: NEXT
                    .fetch_update(Relaxed, Relaxed, |n| n.checked_add(1))
                    .ok()?,
                generation: 1,
                arena: Arena::new(size)?,
                free,
                blocks: BTreeMap::new(),
                allocated: 0,
                delayed: VecDeque::new(),
                held: 0,
                restricted: BTreeMap::new(),
                executable: BTreeSet::new(),
                failure: None,
                inject: None,
                watches: watch::Watches::new(watch),
            }),
        })
    }
    pub fn read(&self) -> RwLockReadGuard<'_, State> {
        self.state.read().unwrap_or_else(|e| e.into_inner())
    }
    pub fn write(&self) -> RwLockWriteGuard<'_, State> {
        self.state.write().unwrap_or_else(|e| e.into_inner())
    }
}
impl Drop for Heap {
    fn drop(&mut self) {
        advance()
    }
}
fn advance() {
    let _ = GENERATIONS.fetch_update(Relaxed, Relaxed, |n| n.checked_add(1));
}
fn slack() -> usize {
    if FIDELITY.load(Relaxed) {
        64
    } else {
        0
    }
}
impl State {
    pub fn count(&self) -> usize {
        self.blocks.len()
    }
    fn changed(&mut self) {
        advance();
        self.generation = self.generation.saturating_add(1)
    }
    pub fn span(&self, address: u64, len: usize) -> Option<Span> {
        let start = address.checked_sub(self.base)? as usize;
        if start >= self.size || len > self.size - start {
            return None;
        }
        Some(start..start + len)
    }
    fn block(&self, x: usize) -> Option<(usize, &Block)> {
        let (&k, b) = self.blocks.range(..=x).next_back()?;
        (x < b.end).then_some((k, b))
    }
    fn covers(&self, r: &Span, mapping: bool) -> bool {
        let mut pos = r.start;
        while pos < r.end {
            let Some((_, b)) = self.block(pos) else {
                return false;
            };
            if mapping && !matches!(b.kind, Kind::Mapping(_)) {
                return false;
            }
            pos = b.end;
        }
        true
    }
    fn allowed(&self, r: &Span, flag: u8) -> bool {
        if self.restricted.is_empty() || r.is_empty() {
            return true;
        }
        self.restricted
            .range(..r.end)
            .rev()
            .take_while(|(_, v)| v.0 > r.start)
            .all(|(_, v)| v.1 & flag != 0)
    }
    pub fn access(&self, r: &Span, write: bool) -> bool {
        self.covers(r, false) && self.allowed(r, if write { WRITE } else { READ })
    }
    // A committed page may hold both free space and live objects. Never
    // let a failed tracked write fall through into an adjacent allocation.
    fn only_mapping_or_free(&self, r: &Span) -> bool {
        self.blocks
            .range(..r.end)
            .rev()
            .take_while(|(_, b)| b.end > r.start)
            .all(|(_, b)| matches!(b.kind, Kind::Mapping(_)))
    }
    pub fn validate(&self, r: &Span, write: bool, cache: Option<&mut Cache>) -> u32 {
        let flag = if write { WRITE } else { READ };
        if let Some(c) = cache {
            if c.owner != 0 && c.owner != self.id {
                return 0;
            }
            c.owner = self.id;
            if r.is_empty() {
                return 1;
            }
            if c.generation == self.generation
                && self.generation != u64::MAX
                && c.write == write as u64
                && c.start <= r.start
                && r.end <= c.end
            {
                return 2;
            }
            let Some((k, b)) = self.block(r.start) else {
                return 0;
            };
            if r.end > b.end {
                return u32::from(!write && self.access(r, false));
            }
            if !self.allowed(r, flag) {
                return 0;
            }
            let (mut start, mut end) = (k, b.end);
            if !self.restricted.is_empty() {
                if let Some((&a, &(z, _))) = self.restricted.range(..=r.start).next_back() {
                    if z > r.start {
                        start = start.max(a);
                        end = end.min(z)
                    } else {
                        start = start.max(z)
                    }
                }
                if let Some((&a, _)) = self.restricted.range(r.start + 1..).next() {
                    end = end.min(a)
                }
            }
            *c = Cache {
                owner: self.id,
                generation: self.generation,
                start,
                end,
                write: write as u64,
            };
            return 1;
        }
        if write {
            u32::from(
                self.block(r.start).is_some_and(|(_, b)| r.end <= b.end) && self.allowed(r, WRITE),
            )
        } else {
            u32::from(self.access(r, false))
        }
    }
    // A direct slot is shared by loads and stores. Any restricted byte
    // routes the entire page back to the checked callbacks.
    fn refresh(&self, r: Span) {
        if self.arena.table().1 == 0 || r.is_empty() {
            return;
        }
        for page in r.start / PAGE..r.end.div_ceil(PAGE) {
            let end = (page + 1) * PAGE;
            let restricted = self
                .restricted
                .range(..end)
                .next_back()
                .is_some_and(|(_, v)| v.0 > page * PAGE);
            self.arena.publish(page, !restricted);
        }
    }
    pub fn build_table(&mut self, bits: usize) -> bool {
        if self.watches.config[0] != 0 {
            return false;
        }
        let prior = self.arena.table().1;
        if !self.arena.build(self.base, bits) {
            return false;
        }
        if prior == 0 {
            self.refresh(0..self.size)
        }
        true
    }
    fn restrict(&mut self, r: Span, mode: u8) {
        if r.is_empty() {
            return;
        }
        while let Some((&start, &(end, old))) = self.restricted.range(..r.end).next_back() {
            if end <= r.start {
                break;
            }
            self.restricted.remove(&start);
            if end > r.end {
                self.restricted.insert(r.end, (end, old));
            }
            if start < r.start {
                self.restricted.insert(start, (r.start, old));
                break;
            }
        }
        if mode != RW {
            self.restricted.insert(r.start, (r.end, mode));
        }
        self.refresh(r);
    }
    pub fn protect(&mut self, address: u64, size: usize, mode: u8, exact: bool) -> Result<()> {
        let mut r = self
            .span(address, size)
            .ok_or("guest protection range is outside the virtual arena")?;
        if exact {
            let b = self
                .blocks
                .get(&r.start)
                .ok_or("guest protection needs an active allocation")?;
            if r.end != b.end && r.end.checked_add(slack()) != Some(b.end) {
                return Err("guest protection range is not an exact active allocation");
            }
            r.end = b.end;
        }
        if !self.covers(&r, false) {
            return Err("guest protection range is not fully allocated");
        }
        if mode != 0 && !self.arena.commit(r.clone()) {
            return Err("guest heap commit failed");
        }
        let mut pos = r.start;
        while pos < r.end {
            let (_, b) = self.block(pos).unwrap();
            let end = b.end.min(r.end);
            if b.kind != Kind::Pinned {
                self.restrict(pos..end, mode)
            }
            pos = end;
        }
        self.changed();
        Ok(())
    }
    fn fault(&mut self, steps: usize) -> bool {
        let Some(n) = self.inject else { return false };
        self.inject = n.checked_sub(steps);
        self.inject.is_none()
    }
    fn failed(&mut self, reason: u64, size: u64, n: usize, align: u64) -> u64 {
        self.failure = Some([
            reason,
            size,
            n as u64,
            align,
            self.allocated as u64,
            self.size as u64,
            self.arena.committed() as u64,
            self.blocks.len() as u64,
            self.free.count as u64,
            self.free.largest() as u64,
        ]);
        0
    }
    pub fn failure_text(&self) -> String {
        let Some([code, size, n, a, used, cap, committed, blocks, free, largest]) = self.failure
        else {
            return "heap-allocation-failure=unavailable".into();
        };
        let reason = match code {
            1 => "no-fitting-extent",
            3 => "metadata-allocation-failure",
            4 => "host-commit-failure",
            _ => "invalid-request",
        };
        format!("heap-allocation-failure reason={reason} requested={size} normalized={n} alignment={a} allocated={used} capacity={cap} committed={committed} allocations={blocks} free-extents={free} largest-free-extent={largest}")
    }
    fn normalize(&self, size: u64, kind: Kind) -> Option<usize> {
        if size > self.size as u64 {
            return None;
        }
        let pad = if matches!(kind, Kind::Mapping(_)) {
            0
        } else {
            slack()
        };
        (size.max(1) as usize)
            .checked_next_multiple_of(16)?
            .checked_add(pad)
    }
    pub fn alloc(&mut self, size: u64, align: u64, kind: Kind, hint: u64) -> u64 {
        if align < 8 || !align.is_power_of_two() {
            return self.failed(0, size, 0, align);
        }
        let align = align.max(16);
        if matches!(kind, Kind::Mapping(_))
            && (size == 0
                || size % PAGE as u64 != 0
                || self.base % PAGE as u64 != 0
                || align < PAGE as u64)
        {
            return self.failed(0, size, 0, align);
        }
        let Some(n) = self.normalize(size, kind) else {
            return self.failed(0, size, 0, align);
        };
        let preferred = self
            .span(hint, n)
            .filter(|_| hint % align == 0)
            .and_then(|r| self.free.containing(r.clone()).map(|key| (key, r.start)));
        let mut fit = preferred.or_else(|| self.free.fit(n, self.base, align));
        if fit.is_none() && !self.delayed.is_empty() {
            self.flush();
            fit = self.free.fit(n, self.base, align)
        }
        let Some((key, x)) = fit else {
            return self.failed(1, size, n, align);
        };
        let span = x..x + n;
        if self.fault(2 + usize::from(x != key)) {
            return self.failed(3, size, n, align);
        }
        let mode = if let Kind::Mapping(mode) = kind {
            if !self.arena.discard(span.clone()) {
                return self.failed(4, size, n, align);
            }
            mode
        } else {
            RW
        };
        if mode != 0 && !self.arena.commit(span.clone()) {
            return self.failed(4, size, n, align);
        }
        if kind == Kind::Zero {
            self.arena.zero(span.clone());
        }
        self.free.carve(key, span.clone());
        self.blocks.insert(
            x,
            Block {
                end: span.end,
                kind,
            },
        );
        if mode != RW {
            self.restrict(span, mode)
        } else {
            self.refresh(span)
        }
        self.allocated += n;
        self.watches.configure(&self.arena, x, n, kind);
        self.changed();
        self.base + x as u64
    }
    fn drain(&mut self, limit: usize) {
        while self.held > limit {
            let span = self.delayed.pop_front().unwrap();
            self.held -= span.len();
            self.free.recycle(span);
        }
    }
    pub fn flush(&mut self) {
        self.drain(0)
    }
    fn release_block(&mut self, x: usize) {
        let b = self.blocks.remove(&x).unwrap();
        self.restrict(x..b.end, RW);
        self.watches.remove(x);
        self.allocated -= b.end - x;
        if slack() != 0 {
            self.delayed.push_back(x..b.end);
            self.held += b.end - x;
            self.drain(LIMIT);
        } else {
            self.free.recycle(x..b.end)
        }
        self.changed();
    }
    pub fn release(&mut self, address: u64, pinned: bool) -> Result<()> {
        if address == 0 {
            return Ok(());
        }
        let x = address.wrapping_sub(self.base) as usize;
        let b = self
            .blocks
            .get(&x)
            .ok_or("guest free pointer is not an active allocation")?;
        if b.kind == Kind::Pinned && !pinned {
            return Err("guest free pointer is pinned");
        }
        if matches!(b.kind, Kind::Mapping(_)) {
            return Err("guest free pointer is a mapping");
        }
        if self.fault(1) {
            return Err("guest free metadata allocation failed");
        }
        self.release_block(x);
        Ok(())
    }
    pub fn realloc(&mut self, address: u64, size: u64) -> Result<u64> {
        if address == 0 {
            return Ok(self.alloc(size, 16, Kind::Normal, 0));
        }
        if size == 0 {
            self.release(address, false)?;
            return Ok(0);
        }
        let x = address.wrapping_sub(self.base) as usize;
        let b = self
            .blocks
            .get(&x)
            .ok_or("guest realloc pointer is not an active allocation")?;
        if !matches!(b.kind, Kind::Normal | Kind::Zero) {
            return Err("guest realloc requires an ordinary allocation");
        }
        let old = b.end - x;
        let Some(n) = self.normalize(size, Kind::Normal) else {
            return Ok(self.failed(0, size, 0, 16));
        };
        if n == old {
            return Ok(address);
        }
        if self.fault(2) {
            return Ok(self.failed(3, size, n, 16));
        }
        if n < old {
            self.restrict(x + n..x + old, RW);
            self.free.recycle(x + n..x + old);
        } else if let Some(key) = self.free.containing(x + old..x + n) {
            if !self.arena.commit(x + old..x + n) {
                return Ok(self.failed(4, size, n, 16));
            }
            self.free.carve(key, x + old..x + n);
            self.refresh(x + old..x + n);
        } else {
            let to = self.alloc(size, 16, Kind::Normal, 0);
            if to != 0 {
                self.arena.copy((to - self.base) as usize, x, old);
                self.release_block(x);
            }
            return Ok(to);
        }
        self.blocks.get_mut(&x).unwrap().end = x + n;
        self.allocated = self.allocated - old + n;
        self.watches.remove(x);
        self.watches.configure(&self.arena, x, n, Kind::Normal);
        self.changed();
        Ok(address)
    }
    pub fn unmap(&mut self, address: u64, size: usize, discard: bool) -> Result<()> {
        let r = self
            .span(address, size)
            .filter(|r| !r.is_empty() && r.start % PAGE == 0 && r.end % PAGE == 0)
            .ok_or("guest mapping range is not page aligned")?;
        if !self.covers(&r, true) {
            return Err("guest mapping range is not fully mapped");
        }
        if self.fault(3) {
            return Err("guest mapping metadata allocation failed");
        }
        if !self.arena.discard(r.clone()) {
            return Err("guest mapping decommit failed");
        }
        if discard {
            let mut pos = r.start;
            while pos < r.end {
                let end = pos + PAGE;
                if !self
                    .restricted
                    .range(..=pos)
                    .next_back()
                    .is_some_and(|(_, v)| v.0 >= end && v.1 == 0)
                    && !self.arena.commit(pos..end)
                {
                    return Err("guest mapping recommit failed");
                }
                pos = end;
            }
            self.refresh(r);
        } else {
            let mut pos = r.start;
            while pos < r.end {
                let k = self.block(pos).unwrap().0;
                let block = self.blocks.remove(&k).unwrap();
                let end = block.end;
                if k < pos {
                    self.blocks.insert(
                        k,
                        Block {
                            end: pos,
                            kind: block.kind,
                        },
                    );
                }
                if end > r.end {
                    self.blocks.insert(r.end, block);
                }
                pos = end;
            }
            self.restrict(r.clone(), RW);
            self.allocated -= r.len();
            self.free.recycle(r.clone());
            self.exec(address, size, false);
        }
        self.changed();
        Ok(())
    }
    pub fn map_file(&mut self, address: u64, n: usize, off: u64, fd: i32) -> bool {
        let Some(r) = n
            .checked_next_multiple_of(PAGE)
            .and_then(|len| self.span(address, len))
        else {
            return false;
        };
        if !self.covers(&r, true) || !self.arena.map_file(r, off, fd) {
            return false;
        }
        self.changed();
        true
    }
    pub fn exec(&mut self, address: u64, len: usize, on: bool) {
        let Some(r) = self.span(address, len).filter(|r| !r.is_empty()) else {
            return;
        };
        for p in r.start / PAGE..r.end.div_ceil(PAGE) {
            if on {
                self.executable.insert(p);
            } else {
                self.executable.remove(&p);
            }
        }
    }
    pub fn executable(&self, address: u64) -> bool {
        self.span(address, 1)
            .is_some_and(|r| self.executable.contains(&(r.start / PAGE)))
    }
    pub fn check(&mut self) -> bool {
        self.flush();
        let Some(mut spans) = self.free.spans() else {
            return false;
        };
        spans.extend(self.blocks.iter().map(|(&x, b)| x..b.end));
        spans.sort_unstable_by_key(|s| s.start);
        let mut cursor = 0;
        for r in spans {
            if r.start != cursor || r.is_empty() {
                return false;
            }
            cursor = r.end
        }
        cursor == self.size
            && self.allocated == self.blocks.iter().map(|(x, b)| b.end - x).sum::<usize>()
    }
}

impl Heap {
    pub fn contains(&self, a: u64) -> bool {
        a.wrapping_sub(self.base) < self.size as u64
    }
    // Keep protection, backing and the copy under the same read lock.
    // A split load may straddle a backed page and a demand-zero page.
    pub fn cpu_load(&self, a: u64, out: &mut [u8], cache: &mut Cache) -> u32 {
        let s = self.read();
        let Some(r) = s.span(a, out.len()) else {
            return 0;
        };
        let status = s.validate(&r, false, Some(cache));
        if status != 0 && s.arena.read(r.start, out) {
            return status;
        }
        if !s.allowed(&r, READ) {
            return 0;
        }
        if s.arena.read(r.start, out) {
            return 3;
        }
        let mut pos = r.start;
        for chunk in out.chunks_mut(PAGE) {
            let first = chunk.len().min(PAGE - pos % PAGE);
            let (left, right) = chunk.split_at_mut(first);
            for part in [left, right] {
                if !s.arena.read(pos, part) {
                    part.fill(0);
                }
                pos += part.len();
            }
        }
        5
    }
    pub fn load(
        &self,
        a: u64,
        out: &mut [u8],
        cache: Option<&mut Cache>,
        untracked: bool,
        gen: Option<&mut u64>,
    ) -> u32 {
        let s = self.read();
        let Some(r) = s.span(a, out.len()) else {
            return 0;
        };
        let status = if untracked {
            u32::from(s.allowed(&r, READ))
        } else {
            s.validate(&r, false, cache)
        };
        if status == 0 || !s.arena.read(r.start, out) {
            return 0;
        }
        if let Some(g) = gen {
            *g = s.watches.generation(&r)
        }
        status
    }
    pub fn store(
        &self,
        a: u64,
        bytes: &[u8],
        cache: Option<&mut Cache>,
        policy: WritePolicy,
        origin: Option<&Origin>,
        gen: Option<&mut u64>,
    ) -> u32 {
        let mut s = self.write();
        let Some(r) = s.span(a, bytes.len()) else {
            return 0;
        };
        let mut status = match policy {
            WritePolicy::CommittedOnly => 0,
            _ => s.validate(&r, true, cache),
        };
        if status == 0
            && !matches!(policy, WritePolicy::Checked)
            && s.allowed(&r, WRITE)
            && s.only_mapping_or_free(&r)
        {
            status = 1;
        }
        if status == 0 {
            return 0;
        }
        let State { arena, watches, .. } = &mut *s;
        if let Some(o) = origin {
            let Some(g) = watches.store(arena, r, bytes, o) else {
                return 0;
            };
            if let Some(slot) = gen {
                *slot = g
            }
        } else if !arena.write(r.start, bytes) {
            return 0;
        }
        status
    }
}

pub fn dispatch(c: &mut crate::Call, name: &str) -> crate::Outcome {
    let heap = c.host.heap().ok_or("guest heap is unavailable")?;
    let (a, b, d) = (c.x(0), c.x(1), c.x(2));
    let mut s = heap.write();
    let address = match name {
        "malloc" => s.alloc(a, 16, Kind::Normal, 0),
        "calloc" => s.alloc(a.saturating_mul(b), 16, Kind::Zero, 0),
        "realloc" => s.realloc(a, b)?,
        "free" => {
            if let Err(e) = s.release(a, false) {
                crate::log(&format!("ISOMR_FREE_TOLERATED ptr={a:x} reason={e}"))
            }
            return c.ret(0);
        }
        "posix_memalign" => {
            if b < 8 || !b.is_power_of_two() {
                return c.ret(22);
            }
            s.alloc(d, b, Kind::Normal, 0)
        }
        "memalign" | "aligned_alloc" if !a.is_power_of_two() => {
            drop(s);
            c.host.set_errno(22);
            return c.ret(0);
        }
        "memalign" | "aligned_alloc" => s.alloc(b, a.max(16), Kind::Normal, 0),
        _ => return Err("unknown allocator import".into()),
    };
    if address == 0 {
        if name != "realloc" || b != 0 {
            crate::log(&format!(
                "ISOMR_HEAP_FAIL import={name} lr={:x} {}",
                c.registers.saved[11],
                s.failure_text()
            ));
            // errno storage may itself be on the guest heap.
            drop(s);
            if name != "posix_memalign" {
                c.host.set_errno(12);
            }
        }
        return c.ret(if name == "posix_memalign" { 12 } else { 0 });
    }
    let watched = s.watches.active((address - heap.base) as usize);
    drop(s);
    if name == "posix_memalign" && !c.host.write(a, &address.to_le_bytes()) {
        heap.write().release(address, false)?;
        return Err("guest posix_memalign output is invalid".into());
    }
    if watched {
        c.host.annotate(
            address,
            c.registers.saved[11],
            c.registers.saved[10],
            c.registers.sp,
        )
    }
    c.ret(if name == "posix_memalign" { 0 } else { address })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn draining_adjacent_quarantined_blocks_restores_one_extent() {
        let heap = Heap::new(0x10000, 4096, [0; 3]).unwrap();
        let mut s = heap.write();
        for _ in 0..32 {
            let p = s.alloc(32, 16, Kind::Normal, 0);
            assert_ne!(p, 0);
            s.release(p, false).unwrap();
        }
        assert!(s.check());
        assert_eq!(s.free.largest(), 4096);
    }

    #[test]
    fn committed_access_obeys_protection_and_unmap() {
        let heap = Heap::new(0x10000, 3 * PAGE, [0; 3]).unwrap();
        let a = heap.write().alloc(3 * 4096, 4096, Kind::Mapping(RW), 0);
        let mut byte = [0];
        assert_eq!(a, 0x10000);
        assert_eq!(
            heap.store(a, &[1], None, WritePolicy::CommittedOnly, None, None),
            1
        );
        heap.write().protect(a, PAGE, READ, false).unwrap();
        assert_eq!(
            heap.store(a, &[2], None, WritePolicy::CommittedOnly, None, None),
            0
        );
        assert_eq!(heap.load(a, &mut byte, None, true, None), 1);
        assert_eq!(byte, [1]);
        heap.write().protect(a, PAGE, 0, false).unwrap();
        assert_eq!(heap.load(a, &mut byte, None, true, None), 0);
        heap.write().unmap(a + 4096, PAGE, false).unwrap();
        assert_eq!(heap.load(a + 4096, &mut byte, None, true, None), 0);
        assert_eq!(heap.load(a + 8192, &mut byte, None, true, None), 1);
        assert!(heap.write().check());
    }

    #[test]
    fn alignment_and_resize_preserve_payload() {
        let heap = Heap::new(0x10010, 65536, [0; 3]).unwrap();
        let a = heap.write().alloc(16, 4096, Kind::Zero, 0);
        assert_ne!(a, 0);
        assert_eq!(a % 4096, 0);
        assert_eq!(
            heap.store(a, &[13; 16], None, WritePolicy::Checked, None, None),
            1
        );
        assert_eq!(heap.write().realloc(a, u64::MAX).unwrap(), 0);
        let b = heap.write().realloc(a, 8192).unwrap();
        let mut data = [0; 16];
        assert_eq!(heap.load(b, &mut data, None, false, None), 1);
        assert_eq!(data, [13; 16]);
        assert!(heap.write().check());
    }

    #[test]
    fn short_jump_buffer_cannot_write_across_a_live_allocation() {
        let heap = Heap::new(0x10000, PAGE, [0; 3]).unwrap();
        let short = heap.write().alloc(16, 16, Kind::Zero, 0);
        let neighbor = heap.write().alloc(16, 16, Kind::Zero, 0);
        assert_eq!(
            heap.store(short, &[7; 16], None, WritePolicy::AddressSpace, None, None),
            1
        );
        for policy in [WritePolicy::AddressSpace, WritePolicy::CommittedOnly] {
            assert_eq!(heap.store(short, &[9; 256], None, policy, None, None), 0);
        }
        let mut data = [1; 16];
        assert_eq!(heap.load(neighbor, &mut data, None, false, None), 1);
        assert_eq!(data, [0; 16]);
        heap.write().release(short, false).unwrap();
        assert_eq!(
            heap.store(
                short,
                &[1; 256],
                None,
                WritePolicy::AddressSpace,
                None,
                None
            ),
            0
        );
    }
}
