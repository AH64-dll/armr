//! A record owns its join handle until join, detach or shutdown claims it.
//! Guest callbacks run without the registry lock. Shutdown also waits for
//! detached workers, whose last access to the host precedes active == 0.
use super::sort::Sort;
use crate::abi::worker_abi::Native;
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Default)]
struct State {
    records: HashMap<u64, Record>,
    active: usize,
    cleanup_started: bool,
    cancelled: usize,
}
struct Record {
    join: Option<JoinHandle<()>>,
    detached: bool,
    result: Option<(u64, bool)>,
}
// A single atomic outcome; zero status is distinct from a still-live process.
// Host cleanup closes admission without inventing a guest exit status.
#[derive(Default)]
struct Exit(AtomicU64);
impl Exit {
    const CLOSING: u64 = 1 << 32;
    const REQUESTED: u64 = 2 << 32;
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) != 0
    }
    fn code(&self) -> Option<i32> {
        let word = self.0.load(Ordering::Acquire);
        ((word & Self::REQUESTED) != 0).then_some(word as u32 as i32)
    }
    fn request(&self, code: i32) {
        let _ = self.0.compare_exchange(
            0,
            Self::REQUESTED | u64::from(code as u32),
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
    fn close(&self) {
        let _ = self
            .0
            .compare_exchange(0, Self::CLOSING, Ordering::AcqRel, Ordering::Acquire);
    }
}
pub struct Workers {
    pub native: Native,
    pub sort: Sort,
    state: Mutex<State>,
    exit: Exit,
    changed: Condvar,
}
impl Workers {
    pub fn new(native: Native) -> Self {
        Self {
            native,
            sort: Sort::default(),
            state: Mutex::default(),
            exit: Exit::default(),
            changed: Condvar::new(),
        }
    }
    pub fn create(self: &Arc<Self>, output: u64, attr: u64, start: u64, arg: u64) -> u64 {
        let h = self.native.host();
        if start == 0 {
            return 22;
        }
        let detached = if attr == 0 {
            false
        } else {
            let Some(flags) = h.read_u32(attr) else {
                return 14;
            };
            flags & 1 != 0
        };
        if !h.write_u64(output, 0) {
            return 14;
        }
        let mut state = self.state.lock().unwrap();
        if self.exit.cancelled() {
            return 11;
        }
        let Some(handle) = h.allocate(64, true) else {
            return 11;
        };
        let status = self.native.prepare(handle, start, arg, detached);
        if status != 0 {
            h.release(handle);
            return status;
        }
        let owner = Arc::clone(self);
        // Publish before the guest starts. A worker calling back into this
        // registry waits until the join handle has been installed.
        if h.write_u64(output, handle) {
            if let Ok(join) = thread::Builder::new()
                .stack_size(8 << 20)
                .spawn(move || owner.run(handle))
            {
                state.records.insert(
                    handle,
                    Record {
                        join: (!detached).then_some(join),
                        detached,
                        result: None,
                    },
                );
                state.active += 1;
                return 0;
            }
            h.write_u64(output, 0);
            self.release(handle);
            11
        } else {
            self.release(handle);
            14
        }
    }
    fn release(&self, handle: u64) {
        self.native.remove(handle);
        self.native.host().release(handle);
    }
    fn run(&self, handle: u64) {
        let (result, ok, cancelled) = self.native.execute(handle);
        let mut state = self.state.lock().unwrap();
        let record = state
            .records
            .get_mut(&handle)
            .expect("active worker has a record");
        record.result = Some((result, ok));
        if record.detached {
            state.records.remove(&handle);
            self.release(handle);
        }
        state.cancelled += usize::from(cancelled);
        state.active -= 1;
        self.changed.notify_all();
    }
    pub fn count(&self, active: bool) -> usize {
        let state = self.state.lock().unwrap();
        if active {
            state.active
        } else {
            state.records.len()
        }
    }
    pub fn join(&self, handle: u64, out: u64) -> u64 {
        let h = self.native.host();
        if h.threads().and_then(|t| t.storage()) == Some(handle) {
            return 35;
        }
        if out != 0 && !h.writable(out, 8) {
            return 14;
        }
        let join = {
            let mut state = self.state.lock().unwrap();
            let Some(join) = state.records.get_mut(&handle).and_then(|r| r.join.take()) else {
                return 22;
            };
            self.native.claim(handle, false);
            join
        };
        let joined = join.join().is_ok();
        let mut state = self.state.lock().unwrap();
        let result = state.records.remove(&handle).and_then(|r| r.result);
        let (value, ok) = result.unwrap_or_default();
        let written = out == 0 || h.write_u64(out, value);
        self.release(handle);
        self.changed.notify_all();
        if !written {
            14
        } else if !joined || !ok {
            5
        } else {
            0
        }
    }
    pub fn detach(&self, handle: u64) -> u64 {
        let mut state = self.state.lock().unwrap();
        let Some(record) = state.records.get_mut(&handle) else {
            return 22;
        };
        if record.join.take().is_none() {
            return 22;
        }
        self.native.claim(handle, true);
        record.detached = true;
        if record.result.is_some() {
            state.records.remove(&handle);
            self.release(handle);
        }
        0
    }
    /// Prove the caller is a currently tracked guest-created worker, not
    /// merely an arbitrary attached native thread or the Activity owner.
    pub(crate) fn is_current_worker(&self) -> bool {
        let Some(handle) = self.native.host().threads().and_then(|t| t.storage()) else {
            return false;
        };
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .records
            .get(&handle)
            .is_some_and(|record| record.result.is_none())
    }
    /// Blocking guest imports and CPU boundaries see the same cancellation.
    pub(crate) fn is_exiting(&self) -> bool {
        self.exit.cancelled()
    }
    pub(crate) fn exit_code(&self) -> Option<i32> {
        self.exit.code()
    }
    /// Publish the first terminal cause under the admission lock. No
    /// worker can be admitted after the process terminal outcome.
    pub(crate) fn request_exit(&self, code: i32) {
        let _guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.exit.request(code);
        self.changed.notify_all();
    }
    // Keep worker admission locked while sealing the actual thread
    // registry. A racing attachment/creation either refuses closure
    // without changing either gate, or is rejected afterward.
    pub(crate) fn seal_orderly(&self, threads: &crate::threads::Threads) -> Result<(), String> {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.active != 0 || !state.records.is_empty() {
            return Err("bionic runtime still has guest workers".into());
        }
        threads.seal_idle()?;
        self.exit.close();
        Ok(())
    }
    pub fn begin_exit(&self) -> Option<usize> {
        let mut state = self.state.lock().unwrap();
        if state.cleanup_started {
            return None;
        }
        state.cleanup_started = true;
        self.exit.close();
        Some(state.records.len())
    }
    pub fn reap(&self, timeout: Option<Duration>) -> Option<(usize, usize)> {
        let mut state = self.state.lock().unwrap();
        state.cleanup_started = true;
        self.exit.close();
        let busy = |s: &mut State| s.active != 0 || s.records.values().any(|r| r.join.is_none());
        if let Some(limit) = timeout {
            let (guard, wait) = self.changed.wait_timeout_while(state, limit, busy).unwrap();
            if wait.timed_out() {
                return None;
            }
            state = guard;
        } else {
            state = self.changed.wait_while(state, busy).unwrap();
        }
        let records = std::mem::take(&mut state.records);
        let counts = (state.cancelled, records.len());
        drop(state);
        for (handle, r) in records {
            if let Some(join) = r.join {
                let _ = join.join();
            }
            self.release(handle);
        }
        Some(counts)
    }
}

#[cfg(test)]
mod tests {
    use super::Exit;
    #[test]
    fn exit_status_is_first_cause_and_zero_is_a_real_status() {
        let exit = Exit::default();
        assert_eq!(exit.code(), None);
        assert!(!exit.cancelled());
        exit.request(0);
        exit.request(8);
        exit.close();
        assert_eq!(exit.code(), Some(0));
        assert!(exit.cancelled());
        let error = Exit::default();
        error.request(-141);
        error.request(0);
        assert_eq!(error.code(), Some(-141));
        let cleanup = Exit::default();
        cleanup.close();
        cleanup.request(0);
        assert!(cleanup.cancelled());
        assert_eq!(cleanup.code(), None);
    }
}
