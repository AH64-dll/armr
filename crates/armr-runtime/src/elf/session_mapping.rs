//! A single CPU session may retain checked bounds of one committed ELF segment,
//! never a raw pointer to guest memory or a copy of writable guest bytes.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
pub(super) struct Lifetime(Arc<AtomicBool>);
impl Default for Lifetime {
    fn default() -> Self {
        Self(Arc::new(AtomicBool::new(true)))
    }
}
impl Drop for Lifetime {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
struct Window {
    graph: usize,
    alive: Arc<AtomicBool>,
    image: Arc<Image>,
    lo: u64,
    hi: u64,
    readable: bool,
    writable: bool,
}
impl Window {
    #[inline]
    fn covers(&self, graph: usize, a: u64, n: usize, write: bool) -> bool {
        self.graph == graph
            && a >= self.lo
            && a < self.hi
            && n as u64 <= self.hi - a
            && (if write { self.writable } else { self.readable })
            && self.alive.load(Ordering::Acquire)
    }
}
#[derive(Default)]
pub(crate) struct SessionMapping(Option<Window>);
impl SessionMapping {
    fn find(&mut self, graph: &RwLock<Graph>, a: u64, n: usize, write: bool) -> Option<&Window> {
        if graph.is_poisoned() {
            return None;
        }
        let id = graph as *const _ as usize;
        if !self.0.as_ref().is_some_and(|w| w.covers(id, a, n, write)) {
            let g = graph.read().ok()?;
            // Pending images can be rolled back/replaced; only cache a settled graph.
            if !g.settled() {
                return None;
            }
            let image = g.at(a)?;
            let i = image
                .segments
                .partition_point(|s| s.guest_start <= a)
                .checked_sub(1)?;
            let seg = image.segments.get(i)?;
            let (mut lo, mut hi) = (
                seg.guest_start,
                seg.guest_start.checked_add(seg.memory_size)?,
            );
            let mut writable = seg.flags & WRITE != 0;
            // Split at every applicable RELRO boundary, including reads that
            // may later receive a write. A transfer crossing a boundary falls
            // back to the original whole-access validator (no partial copy).
            if writable {
                for &(x, y) in &image.relro {
                    if a < x {
                        hi = hi.min(x);
                    } else if a >= y {
                        lo = lo.max(y);
                    } else {
                        lo = lo.max(x);
                        hi = hi.min(y);
                        writable = false;
                    }
                }
            }
            let w = Window {
                graph: id,
                alive: g.lifetime.0.clone(),
                image: image.clone(),
                lo,
                hi,
                readable: seg.flags & READ != 0,
                writable,
            };
            if !w.covers(id, a, n, write) {
                return None;
            }
            self.0 = Some(w);
        }
        self.0.as_ref()
    }
    pub(crate) fn read(&mut self, g: &RwLock<Graph>, a: u64, out: &mut [u8]) -> bool {
        let Some(w) = self.find(g, a, out.len(), false) else {
            return false;
        };
        let Ok(bytes) = w.image.memory.read() else {
            return false;
        };
        let i = (a - w.image.base) as usize;
        let Some(src) = bytes.get(i..i + out.len()) else {
            return false;
        };
        out.copy_from_slice(src);
        true
    }
    pub(crate) fn write(&mut self, g: &RwLock<Graph>, a: u64, input: &[u8]) -> bool {
        let Some(w) = self.find(g, a, input.len(), true) else {
            return false;
        };
        let Ok(mut bytes) = w.image.memory.write() else {
            return false;
        };
        let i = (a - w.image.base) as usize;
        let Some(dst) = bytes.get_mut(i..i + input.len()) else {
            return false;
        };
        dst.copy_from_slice(input);
        true
    }
}
