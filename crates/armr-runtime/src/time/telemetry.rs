//! One sampling window at a time. End closes admission before waiting for
//! outstanding sleeps. No sampling mutex is held while executing a backend.
use crate::{abi::time_abi::Backend, Call};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Condvar, Mutex,
};
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Bucket {
    lr: u64,
    parent: u64,
    tid: u32,
    valid: bool,
    count: u64,
    requested: u64,
    max_request: u64,
    body: u64,
    max_body: u64,
}
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Overflow {
    table: bool,
    admission: bool,
    count: bool,
    requested: bool,
    body: bool,
}
impl Bucket {
    pub fn add(&mut self, ns: u64, elapsed: u64, errors: &mut Overflow) -> bool {
        let n = self.count.checked_add(1);
        let requested = self.requested.checked_add(ns);
        let body = self.body.checked_add(elapsed);
        errors.count |= n.is_none();
        errors.requested |= requested.is_none();
        errors.body |= body.is_none();
        let (Some(n), Some(requested), Some(body)) = (n, requested, body) else {
            return false;
        };
        self.count = n;
        self.requested = requested;
        self.max_request = self.max_request.max(ns);
        self.body = body;
        self.max_body = self.max_body.max(elapsed);
        true
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Snapshot {
    enabled: bool,
    complete: bool,
    generation: u64,
    len: usize,
    buckets: [Bucket; 128],
    residual: Bucket,
    aggregate: Bucket,
    overflow: Overflow,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            enabled: false,
            complete: true,
            generation: 0,
            len: 0,
            buckets: [Bucket::default(); 128],
            residual: Bucket::default(),
            aggregate: Bucket::default(),
            overflow: Overflow::default(),
        }
    }
}
impl Snapshot {
    fn record(&mut self, key: Bucket, elapsed: u64) {
        let ok = self.aggregate.add(500000, elapsed, &mut self.overflow);
        let dest = if let Some(i) = self.buckets[..self.len]
            .iter()
            .position(|b| b.lr == key.lr && b.parent == key.parent && b.tid == key.tid)
        {
            &mut self.buckets[i]
        } else if self.len < self.buckets.len() {
            self.buckets[self.len] = key;
            self.len += 1;
            &mut self.buckets[self.len - 1]
        } else {
            self.overflow.table = true;
            &mut self.residual
        };
        if ok {
            dest.add(500000, elapsed, &mut self.overflow);
        }
    }
}
#[derive(Default)]
struct Window {
    snapshot: Snapshot,
    accepting: bool,
    in_flight: usize,
    closing: bool,
}
#[derive(Default)]
pub struct Telemetry {
    state: Mutex<Window>,
    idle: Condvar,
    pub reads: AtomicUsize,
}
impl Telemetry {
    pub fn begin(&self) -> u64 {
        let mut w = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if w.accepting || w.closing || w.in_flight != 0 {
            return 0;
        }
        let Some(generation) = w.snapshot.generation.checked_add(1) else {
            return 0;
        };
        w.snapshot = Snapshot {
            enabled: true,
            generation,
            ..Default::default()
        };
        w.accepting = true;
        generation
    }
    pub fn end(&self, generation: u64) -> Snapshot {
        let mut w = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !w.accepting || w.snapshot.generation != generation {
            return Snapshot::default();
        }
        w.accepting = false;
        w.closing = true;
        let mut w = self
            .idle
            .wait_while(w, |w| w.in_flight != 0)
            .unwrap_or_else(|e| e.into_inner());
        w.closing = false;
        w.snapshot.complete = w.snapshot.overflow == Overflow::default();
        w.snapshot
    }
    pub fn admit<'a>(&'a self, c: &Call, backend: &'a Backend) -> Option<Admission<'a>> {
        let tid = c.host.thread_id();
        let start = backend.now()?;
        let mut w = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !w.accepting {
            return None;
        }
        let (Some(tid), Some(n)) = (tid, w.in_flight.checked_add(1)) else {
            w.snapshot.overflow.admission = true;
            return None;
        };
        w.in_flight = n;
        drop(w);
        let mut admission = Admission {
            owner: self,
            backend,
            start,
            key: Bucket {
                lr: c.registers.saved[11],
                tid,
                ..Default::default()
            },
            success: false,
        };
        let fp = c.registers.saved[10];
        if fp != 0 && fp % 16 == 0 {
            if let Some(parent) = backend.parent(fp) {
                self.reads.fetch_add(1, Ordering::Relaxed);
                admission.key.parent = parent;
                admission.key.valid = parent != 0;
            }
        }
        Some(admission)
    }
}
pub struct Admission<'a> {
    owner: &'a Telemetry,
    backend: &'a Backend,
    start: i64,
    key: Bucket,
    pub success: bool,
}
impl Drop for Admission<'_> {
    fn drop(&mut self) {
        let end = self.backend.now();
        let mut w = self.owner.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(end) = end.filter(|_| self.success) {
            w.snapshot
                .record(self.key, end.saturating_sub(self.start).max(0) as u64);
        }
        w.in_flight -= 1;
        if w.in_flight == 0 {
            self.owner.idle.notify_all()
        }
    }
}
