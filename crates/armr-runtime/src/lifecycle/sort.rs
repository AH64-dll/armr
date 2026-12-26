//! Compare in a single guest session per operation. Never hold a telemetry
//! lock across a guest call: comparators may themselves use qsort.
use crate::{abi::worker_abi::Executor, Host, Outcome};
use std::{
    sync::{
        atomic::{AtomicU32, AtomicU64, Ordering},
        Mutex,
    },
    time::Instant,
};

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Snapshot {
    started: u64,
    completed: u64,
    failed: u64,
    comparisons: u64,
    swaps: u64,
    wall: u64,
    setup: u64,
    compare: u64,
    swap: u64,
}
#[derive(Default)]
pub struct Sort {
    pub mode: AtomicU32,
    pub algorithm: AtomicU32,
    sequence: AtomicU64,
    pub totals: Mutex<Snapshot>,
}
fn range(name: &str, base: u64, n: u64, size: u64, cmp: u64) -> Result<u64, String> {
    let len = n.checked_mul(size).unwrap_or(0);
    if base == 0 || len == 0 || cmp == 0 {
        return Err(format!("{name} arguments are invalid"));
    }
    base.checked_add(len - 1)
        .ok_or_else(|| format!("{name} array range overflows"))?;
    Ok(len)
}
pub fn search(h: &Host, key: u64, base: u64, n: u64, size: u64, cmp: u64) -> Result<u64, String> {
    if n == 0 {
        return Ok(0);
    }
    if key == 0 {
        return Err("bsearch arguments are invalid".into());
    }
    let len = range("bsearch", base, n, size, cmp)?;
    if !h.read(base, &mut [0]) || !h.read(base + (len - 1), &mut [0]) {
        return Err("bsearch array range is unreadable".into());
    }
    let mut executor = h.executor()?;
    let (mut lo, mut hi) = (0, n);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let ptr = base + mid * size;
        let order = executor.invoke(cmp, key, ptr)? as i32;
        if order == 0 {
            return Ok(ptr);
        }
        if order < 0 {
            hi = mid
        } else {
            lo = mid + 1
        }
    }
    Ok(0)
}

fn elapsed(start: Option<Instant>) -> u64 {
    start.map_or(0, |s| s.elapsed().as_nanos() as u64)
}
impl Sort {
    pub fn run(&self, h: &Host, base: u64, n: u64, size: u64, cmp: u64) -> Outcome {
        if n == 0 {
            return Ok(());
        }
        let len = range("qsort", base, n, size, cmp)?;
        if !h.writable(base, len as usize) {
            return Err("qsort array range is not writable".into());
        }
        if n == 1 {
            return Ok(());
        }
        let mode = self.mode.load(Ordering::Acquire);
        let start = (mode != 0).then(Instant::now);
        if mode != 0 {
            self.totals.lock().unwrap().started += 1
        }
        let seq = if mode == 2 {
            let seq = self.sequence.fetch_add(1, Ordering::Relaxed) + 1;
            crate::abi::worker_abi::operation_line(format!("ISOMR_BIONIC_QSORT_OPERATION sequence={seq} state=begin count={n} element-size={size}"));
            seq
        } else {
            0
        };
        let mut stats = Snapshot::default();
        let setup = (mode != 0).then(Instant::now);
        let executor = h.executor();
        stats.setup = elapsed(setup);
        let result = executor.and_then(|executor| {
            let mut array = Array {
                h,
                executor,
                base,
                size,
                cmp,
                stats: &mut stats,
                measure: mode != 0,
            };
            if self.algorithm.load(Ordering::Acquire) == 1 {
                array.partition(0, n)
            } else {
                array.heap(n)
            }
        });
        if mode != 0 {
            let wall = elapsed(start);
            let Snapshot {
                comparisons,
                swaps,
                setup,
                compare,
                swap,
                ..
            } = stats;
            let mut t = self.totals.lock().unwrap();
            t.completed += 1;
            t.failed += u64::from(result.is_err());
            t.comparisons += comparisons;
            t.swaps += swaps;
            t.wall += wall;
            t.setup += setup;
            t.compare += compare;
            t.swap += swap;
            drop(t);
            if mode == 2 {
                let status = if result.is_ok() { "pass" } else { "fail" };
                let residual = wall.saturating_sub(setup + compare + swap);
                crate::abi::worker_abi::operation_line(format!("ISOMR_BIONIC_QSORT_OPERATION sequence={seq} state=end result={status} comparisons={comparisons} swaps={swaps} wall-ns={wall} executor-setup-wall-ns={setup} comparator-wall-ns={compare} swap-wall-ns={swap} residual-wall-ns={residual}"));
            }
        }
        result
    }
}
struct Array<'a> {
    h: &'a Host,
    executor: Executor<'a>,
    base: u64,
    size: u64,
    cmp: u64,
    stats: &'a mut Snapshot,
    measure: bool,
}
impl Array<'_> {
    fn ptr(&self, i: u64) -> u64 {
        self.base + i * self.size
    }
    fn compare(&mut self, i: u64, j: u64) -> Result<i32, String> {
        let start = self.measure.then(Instant::now);
        let result = self.executor.invoke(self.cmp, self.ptr(i), self.ptr(j));
        if self.measure {
            self.stats.comparisons += 1;
            self.stats.compare += elapsed(start)
        }
        result.map(|v| v as i32)
    }
    fn swap(&mut self, i: u64, j: u64) -> Outcome {
        if i == j {
            return Ok(());
        }
        let start = self.measure.then(Instant::now);
        let (mut left, mut right) = ([0; 512], [0; 512]);
        let mut offset = 0;
        while offset < self.size {
            let n = (self.size - offset).min(512) as usize;
            let (a, b) = (self.ptr(i) + offset, self.ptr(j) + offset);
            if !self.h.read(a, &mut left[..n])
                || !self.h.read(b, &mut right[..n])
                || !self.h.write(a, &right[..n])
                || !self.h.write(b, &left[..n])
            {
                return Err("qsort guest swap failed".into());
            }
            offset += n as u64
        }
        if self.measure {
            self.stats.swaps += 1;
            self.stats.swap += elapsed(start)
        }
        Ok(())
    }
    fn sift(&mut self, mut i: u64, n: u64) -> Outcome {
        while i < n / 2 {
            let child = 2 * i + 1;
            let mut top = i;
            if self.compare(i, child)? < 0 {
                top = child
            }
            if child + 1 < n && self.compare(top, child + 1)? < 0 {
                top = child + 1
            }
            if top == i {
                break;
            }
            self.swap(i, top)?;
            i = top;
        }
        Ok(())
    }
    fn heap(&mut self, n: u64) -> Outcome {
        for i in (0..n / 2).rev() {
            self.sift(i, n)?
        }
        for end in (1..n).rev() {
            self.swap(0, end)?;
            self.sift(0, end)?
        }
        Ok(())
    }
    fn median(&mut self, a: u64, b: u64, c: u64) -> Result<u64, String> {
        if self.compare(a, b)? < 0 {
            if self.compare(b, c)? < 0 {
                return Ok(b);
            }
            Ok(if self.compare(a, c)? < 0 { c } else { a })
        } else {
            if self.compare(b, c)? > 0 {
                return Ok(b);
            }
            Ok(if self.compare(a, c)? < 0 { a } else { c })
        }
    }
    fn insertion(&mut self, first: u64, n: u64) -> Outcome {
        for i in first + 1..first + n {
            for j in (first + 1..=i).rev() {
                if self.compare(j - 1, j)? <= 0 {
                    break;
                }
                self.swap(j - 1, j)?
            }
        }
        Ok(())
    }
    // Three-way partition with equal keys parked at the two ends. Only
    // recurse on the smaller side to bound stack use for hostile orderings.
    fn partition(&mut self, mut first: u64, mut n: u64) -> Outcome {
        while n > 1 {
            if n < 7 {
                return self.insertion(first, n);
            }
            let last = first + n - 1;
            let mut pivot = first + n / 2;
            let (mut low, mut high) = (first, last);
            if n > 40 {
                let d = n / 8;
                low = self.median(first, first + d, first + 2 * d)?;
                pivot = self.median(pivot - d, pivot, pivot + d)?;
                high = self.median(last - 2 * d, last - d, last)?;
            }
            if n > 7 {
                pivot = self.median(low, pivot, high)?
            }
            self.swap(first, pivot)?;
            let (mut a, mut b, mut c, mut d) = (first + 1, first + 1, last, last);
            let mut exchanged = false;
            loop {
                while b <= c {
                    let order = self.compare(b, first)?;
                    if order > 0 {
                        break;
                    }
                    if order == 0 {
                        self.swap(a, b)?;
                        a += 1;
                        exchanged = true
                    }
                    b += 1;
                }
                while b <= c {
                    let order = self.compare(c, first)?;
                    if order < 0 {
                        break;
                    }
                    if order == 0 {
                        self.swap(c, d)?;
                        d -= 1;
                        exchanged = true
                    }
                    c -= 1;
                }
                if b > c {
                    break;
                }
                self.swap(b, c)?;
                exchanged = true;
                b += 1;
                c -= 1;
            }
            if !exchanged {
                return self.insertion(first, n);
            }
            let (left, right) = (b - a, d - c);
            let l = (a - first).min(left);
            let r = (last - d).min(right);
            for i in 0..l {
                self.swap(first + i, b - l + i)?
            }
            for i in 0..r {
                self.swap(b + i, first + n - r + i)?
            }
            let right_base = first + n - right;
            if left < right {
                self.partition(first, left)?;
                first = right_base;
                n = right
            } else {
                self.partition(right_base, right)?;
                n = left
            }
        }
        Ok(())
    }
}
