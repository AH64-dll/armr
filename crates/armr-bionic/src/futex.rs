//! Process-private 32-bit guest futexes (AArch64 syscall 98, ops 0x80/0x81).
//! The memory accessor takes the address-space lock only for the word load.
//! Never enter with the address-space lock held: ordering is queue -> memory.
//! Guest writers must store the new value before calling wake and release any memory lock.
use crate::Errno;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};

struct Node {
    selected: AtomicBool,
    wake: Condvar,
}
#[derive(Default)]
struct State {
    stopped: bool,
    count: usize,
    queues: BTreeMap<u64, VecDeque<Arc<Node>>>,
}
#[derive(Default)]
pub struct Futexes {
    state: Mutex<State>,
}
impl Futexes {
    pub fn wait(
        &self,
        addr: u64,
        expected: u32,
        timeout: Option<Duration>,
        load: impl FnOnce(u64) -> Result<u32, Errno>,
    ) -> Result<(), Errno> {
        if addr & 3 != 0 {
            return Err(Errno::INVAL);
        }
        if addr == 0 {
            return Err(Errno::FAULT);
        }
        let end = timeout
            .map(|d| Instant::now().checked_add(d).ok_or(Errno::INVAL))
            .transpose()?;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.stopped {
            return Err(Errno::INTR);
        }
        if load(addr)? != expected {
            return Err(Errno::AGAIN);
        }
        if state.count >= 4096 {
            return Err(Errno::AGAIN);
        }
        let n = Arc::new(Node {
            selected: AtomicBool::new(false),
            wake: Condvar::new(),
        });
        state.queues.entry(addr).or_default().push_back(n.clone());
        state.count += 1;
        let result = loop {
            if n.selected.load(Ordering::Relaxed) {
                break Ok(());
            }
            if state.stopped {
                break Err(Errno::INTR);
            }
            if let Some(t) = end {
                let remaining = t.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break Err(Errno(110));
                }
                state = n
                    .wake
                    .wait_timeout(state, remaining.min(Duration::from_secs(86400)))
                    .unwrap_or_else(|p| p.into_inner())
                    .0;
            } else {
                state = n.wake.wait(state).unwrap_or_else(|p| p.into_inner());
            }
        };
        if let Some(q) = state.queues.get_mut(&addr) {
            q.retain(|x| !Arc::ptr_eq(x, &n));
            if q.is_empty() {
                state.queues.remove(&addr);
            }
        }
        state.count -= 1;
        result
    }
    pub fn wake(
        &self,
        addr: u64,
        max: u32,
        load: impl FnOnce(u64) -> Result<u32, Errno>,
    ) -> Result<u32, Errno> {
        if addr & 3 != 0 {
            return Err(Errno::INVAL);
        }
        if addr == 0 {
            return Err(Errno::FAULT);
        }
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.stopped {
            return Err(Errno::INTR);
        }
        load(addr)?;
        let mut count = 0;
        if let Some(q) = state.queues.get(&addr) {
            for n in q {
                if count == max {
                    break;
                }
                if !n.selected.swap(true, Ordering::Relaxed) {
                    n.wake.notify_one();
                    count += 1;
                }
            }
        }
        Ok(count)
    }
    pub fn stop(&self) {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        s.stopped = true;
        for n in s.queues.values().flatten() {
            n.wake.notify_one();
        }
    }
}
