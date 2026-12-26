//! AArch64 procedure-call standard, independent of the Dynarmic callbacks.
//! The two argument banks spill independently in source order.
pub mod diagnostics;
pub mod memory;
pub mod pool;
use crate::heap::{Heap, WritePolicy};
#[repr(C)]
pub struct Argument {
    pub kind: u8,
    pub bits: [u64; 2],
}
#[repr(C)]
#[derive(Default)]
pub struct Frame {
    pub x: [u64; 8],
    pub v: [[u64; 2]; 8],
    pub sp: u64,
}
const OVERSIZE: &str = "guest call stack image is oversized";
fn aligned(n: usize, align: usize) -> Result<usize, &'static str> {
    Ok(n.checked_add(align - 1).ok_or(OVERSIZE)? & !(align - 1))
}
impl Frame {
    fn layout(args: &[Argument], base: u64, size: usize) -> Result<(Self, Vec<u8>), &'static str> {
        let top = base.checked_add(size as u64).ok_or(OVERSIZE)?;
        if top % 16 != 0 {
            return Err("guest call stack is misaligned");
        }
        let mut frame = Self::default();
        let (mut x, mut v) = (0, 0);
        let mut stack = Vec::new();
        for arg in args {
            let [lo, hi] = arg.bits;
            let pair = match arg.kind {
                0 | 2 => [lo, 0],
                1 => [lo & 0xffff_ffff, 0],
                3 => [lo, hi],
                _ => return Err("guest call argument kind is unsupported"),
            };
            if arg.kind == 0 && x < 8 {
                frame.x[x] = lo;
                x += 1;
            } else if arg.kind != 0 && v < 8 {
                frame.v[v] = pair;
                v += 1;
            } else {
                let width = if arg.kind == 3 { 16 } else { 8 };
                let offset = aligned(stack.len(), width)?;
                let end = offset
                    .checked_add(width)
                    .filter(|&e| e <= size)
                    .ok_or(OVERSIZE)?;
                stack.resize(end, 0);
                stack[offset..offset + 8].copy_from_slice(&pair[0].to_le_bytes());
                if width == 16 {
                    stack[offset + 8..end].copy_from_slice(&hi.to_le_bytes())
                }
            }
        }
        let padded = aligned(stack.len(), 16)?;
        if padded > size {
            return Err(OVERSIZE);
        }
        stack.resize(padded, 0);
        frame.sp = top - padded as u64;
        Ok((frame, stack))
    }
    pub fn stage(
        heap: &Heap,
        args: &[Argument],
        base: u64,
        size: usize,
    ) -> Result<Self, &'static str> {
        let (frame, stack) = Self::layout(args, base, size)?;
        // Clear stale stack pointers from earlier calls, never below the
        // allocation, even on a 4 KiB stack or after a large argument spill.
        if !clear(heap, frame.sp.saturating_sub(65536).max(base), frame.sp)
            || (!stack.is_empty()
                && heap.store(frame.sp, &stack, None, WritePolicy::Checked, None, None) == 0)
        {
            return Err("guest call stack staging failed");
        }
        Ok(frame)
    }
}
pub fn clear(heap: &Heap, mut start: u64, end: u64) -> bool {
    static ZERO: [u8; 65536] = [0; 65536];
    if end < start {
        return false;
    }
    while start < end {
        let n = (end - start).min(ZERO.len() as u64) as usize;
        if heap.store(start, &ZERO[..n], None, WritePolicy::Checked, None, None) == 0 {
            return false;
        }
        start += n as u64;
    }
    true
}

pub fn category(name: &str, x0: u64, x2: u64) -> u8 {
    match name {
        "pthread_cond_wait" | "pthread_cond_timedwait" => 0,
        "pthread_mutex_lock" | "pthread_rwlock_rdlock" | "pthread_rwlock_wrlock" => 1,
        "syscall" if x0 == 98 && x2 == 0x80 => 2,
        "pthread_once" | "pthread_join" => 3,
        "qsort" | "bsearch" => 4,
        "malloc" | "calloc" | "realloc" | "free" | "posix_memalign" | "aligned_alloc"
        | "memalign" | "valloc" | "pvalloc" | "malloc_usable_size" => 5,
        _ if ["__isomr_jni_", "__isomr_jvm_", "gl", "egl"]
            .iter()
            .any(|prefix| name.starts_with(prefix)) =>
        {
            6
        }
        _ => 7,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_stack_does_not_clear_adjacent_allocation() {
        let heap = Heap::new(0x10000, 131072, [0; 3]).unwrap();
        let allocation = heap
            .write()
            .alloc(65536, 4096, crate::heap::Kind::Mapping(3), 0);
        let base = heap
            .write()
            .alloc(4096, 4096, crate::heap::Kind::Mapping(3), 0);
        assert_eq!(base, allocation + 65536);
        for a in [base - 8, base] {
            assert_ne!(
                heap.store(a, &[9; 8], None, WritePolicy::Checked, None, None),
                0
            );
        }
        let args: Vec<_> = (0..9)
            .map(|n| Argument {
                kind: 0,
                bits: [n, 0],
            })
            .collect();
        let frame = Frame::stage(&heap, &args, base, 4096).unwrap();
        assert_eq!(frame.sp, base + 4080);
        let mut buf = [0; 16];
        assert_ne!(heap.load(base - 8, &mut buf[..8], None, false, None), 0);
        assert_ne!(heap.load(base, &mut buf[8..], None, false, None), 0);
        assert_eq!(&buf[..8], &[9; 8]);
        assert_eq!(&buf[8..], &[0; 8]);
        assert_ne!(heap.load(frame.sp, &mut buf, None, false, None), 0);
        assert_eq!(u128::from_le_bytes(buf), 8);
    }
    #[test]
    fn mixed_spills_align_wide_values_and_clear_float_padding() {
        let mut args = (0..9)
            .map(|i| Argument {
                kind: 0,
                bits: [i, 0],
            })
            .collect::<Vec<_>>();
        args.extend((0..8).map(|i| Argument {
            kind: 2,
            bits: [100 + i, 999],
        }));
        args.push(Argument {
            kind: 3,
            bits: [200, 201],
        });
        args.push(Argument {
            kind: 1,
            bits: [u64::MAX, 0],
        });
        let (frame, bytes) = Frame::layout(&args, 0x1000, 4096).unwrap();
        assert_eq!(frame.sp, 0x2000 - 48);
        assert_eq!(frame.x[7], 7);
        assert_eq!(frame.v[7], [107, 0]);
        let words = bytes
            .chunks_exact(8)
            .map(|w| u64::from_le_bytes(w.try_into().unwrap()))
            .collect::<Vec<_>>();
        assert_eq!(words, [8, 0, 200, 201, u32::MAX as u64, 0]);
        assert!(Frame::layout(&args, 0x1000, 32).is_err());
        assert!(Frame::layout(&args, u64::MAX - 15, 16).is_err());
    }
}

/// Tick accounting is per session. The lifetime counter spans guest calls.
#[derive(Default)]
#[repr(C)]
pub struct Budget {
    pub executed: u64,
    pub remaining: u64,
    pub slice: u64,
}
impl Budget {
    pub fn charge(&mut self, ticks: u64) {
        self.executed = self.executed.saturating_add(ticks);
        self.remaining = self.remaining.saturating_sub(ticks);
        self.slice = self.slice.saturating_sub(ticks);
    }
}
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Action {
    Run,
    Resume,
    InterSlice,
}
pub enum Halt {
    Stop,
    Breakpoint,
    Yield,
}
pub trait Session {
    fn budget(&mut self) -> &mut Budget;
    fn run(&mut self) -> Halt;
    fn resume(&mut self) -> bool;
    fn inter_slice(&mut self) -> Option<u64>;
}
/// Dynarmic yields at an owner callback, a synthesized breakpoint or a
/// terminal halt. A callback can change the next slice only. Renewing
/// sessions have separately opted in to replenishing the total budget.
pub fn drive(session: &mut impl Session, total: u64, slice: u64, renew: bool) {
    session.budget().remaining = total;
    session.budget().slice = if slice == 0 { total } else { total.min(slice) };
    loop {
        match session.run() {
            Halt::Stop => break,
            Halt::Breakpoint => {
                if !session.resume() || session.budget().remaining == 0 {
                    break;
                }
            }
            Halt::Yield => {
                let budget = session.budget();
                if slice == 0 || budget.slice != 0 || (!renew && budget.remaining == 0) {
                    break;
                }
                let Some(next) = session.inter_slice() else {
                    break;
                };
                let ticks = if next == 0 { slice } else { next };
                let budget = session.budget();
                if renew {
                    budget.remaining = ticks
                }
                budget.slice = budget.remaining.min(ticks);
            }
        }
    }
}

/// Bounded Space-Saving histogram. The eviction count is the uncertainty
/// of the new estimate, not a sample of the new instruction's registers.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Pc {
    key: [u64; 3],
    ranges: [[u64; 2]; 10],
    samples: u64,
    error: u64,
}
pub fn sample(entries: &mut [Pc], key: [u64; 3], values: [u64; 10]) {
    if key[0] == 0 || entries.is_empty() {
        return;
    }
    let mut min = 0;
    for i in 0..entries.len() {
        let e = &mut entries[i];
        if e.samples == 0 {
            min = i;
            break;
        }
        if e.key == key {
            for (range, v) in e.ranges.iter_mut().zip(values) {
                range[0] = range[0].min(v);
                range[1] = range[1].max(v)
            }
            e.samples = e.samples.saturating_add(1);
            return;
        }
        if e.samples < entries[min].samples {
            min = i
        }
    }
    let error = entries[min].samples;
    entries[min] = Pc {
        key,
        ranges: values.map(|v| [v, v]),
        samples: error.saturating_add(1),
        error,
    };
}
#[cfg(test)]
mod scheduler_tests {
    use super::*;
    #[derive(Default)]
    struct Test {
        budget: Budget,
        runs: Vec<u64>,
        callbacks: usize,
    }
    impl Session for Test {
        fn budget(&mut self) -> &mut Budget {
            &mut self.budget
        }
        fn run(&mut self) -> Halt {
            let amount = self.budget.slice;
            self.runs.push(amount);
            self.budget.charge(amount);
            Halt::Yield
        }
        fn resume(&mut self) -> bool {
            unreachable!()
        }
        fn inter_slice(&mut self) -> Option<u64> {
            self.callbacks += 1;
            match self.callbacks {
                1 => Some(7),
                2 => Some(0),
                _ => None,
            }
        }
    }
    #[test]
    fn slice_override_is_temporary_and_total_budget_is_enforced() {
        let mut t = Test::default();
        drive(&mut t, 10, 4, false);
        assert_eq!(t.runs, [4, 6]);
        assert_eq!(t.callbacks, 1);
        t.runs.clear();
        t.callbacks = 0;
        drive(&mut t, 4, 4, true);
        assert_eq!(t.runs, [4, 7, 4]);
        assert_eq!(t.budget.executed, 25);
        t.budget.charge(u64::MAX);
        assert_eq!(t.budget.executed, u64::MAX);
        assert_eq!(t.budget.remaining, 0)
    }
    #[test]
    fn evicted_pcs_restart_register_ranges() {
        let mut entries = [Pc::default(); 2];
        sample(&mut entries, [1, 2, 3], [8; 10]);
        sample(&mut entries, [1, 2, 3], [2; 10]);
        sample(&mut entries, [2, 2, 3], [10; 10]);
        sample(&mut entries, [3, 2, 3], [5; 10]);
        assert_eq!(entries[0].ranges[9], [2, 8]);
        assert_eq!(entries[1].ranges[9], [5, 5]);
        assert_eq!(entries[1].samples, 2);
        assert_eq!(entries[1].error, 1);
    }
}

#[repr(C)]
#[derive(Default)]
pub struct ImportStats {
    calls: u64,
    wall: u64,
    maximum: u64,
    slow: u64,
    slow_wall: u64,
    requests: u64,
    requested: u64,
    longest: u64,
    valid: u8,
}
impl ImportStats {
    pub fn elapsed(&mut self, ns: u64) {
        self.calls = self.calls.saturating_add(1);
        self.wall = self.wall.saturating_add(ns);
        self.maximum = self.maximum.max(ns);
        if ns > 1_000_000 {
            self.slow = self.slow.saturating_add(1);
            self.slow_wall = self.slow_wall.saturating_add(ns);
        }
    }
    pub fn sleep(&mut self, count: u64, total: u64, maximum: u64) {
        if self.valid == 0 {
            return;
        }
        if let (Some(n), Some(ns)) = (
            self.requests.checked_add(count),
            self.requested.checked_add(total),
        ) {
            self.requests = n;
            self.requested = ns;
            self.longest = self.longest.max(maximum);
        } else {
            self.valid = 0;
        }
    }
}
#[test]
fn slow_threshold_and_sleep_overflow() {
    let mut stats = ImportStats {
        valid: 1,
        ..Default::default()
    };
    stats.elapsed(1_000_000);
    stats.elapsed(1_000_001);
    assert_eq!((stats.slow, stats.wall), (1, 2_000_001));
    stats.sleep(2, u64::MAX, 7);
    stats.sleep(1, 1, 9);
    stats.sleep(1, 0, 11);
    assert_eq!((stats.requests, stats.longest, stats.valid), (2, 7, 0));
}
