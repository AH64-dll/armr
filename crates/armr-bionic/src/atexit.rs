//! Process-scope C++ ABI finalizer registration. Native guest callbacks are opaque data.
//! One session teardown owner drives each pass and acknowledges only successful calls.
use std::collections::VecDeque;

/// Passed to the C++ runtime as `ArmrRtFinalizer`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finalizer {
    pub function: u64,
    pub argument: u64,
    pub dso: u64,
}
pub struct Finalizers {
    registered: Vec<Finalizer>,
    pending: VecDeque<Finalizer>,
    max: usize,
}
impl Default for Finalizers {
    fn default() -> Self {
        Self::new(4096)
    }
}
impl Finalizers {
    pub fn new(limit: usize) -> Self {
        Self {
            registered: Vec::new(),
            pending: VecDeque::new(),
            max: limit.min(65536),
        }
    }
    pub fn register(&mut self, f: Finalizer) -> bool {
        if f.function == 0 || self.count() >= self.max {
            return false;
        }
        self.registered.push(f);
        true
    }
    pub fn count(&self) -> usize {
        self.registered.len() + self.pending.len()
    }
    /// Preserve pass boundaries: a callback registered during the pass runs
    /// in the next pass, never before its siblings in the saved pending suffix.
    pub fn next_pending(&mut self) -> Option<Finalizer> {
        if self.pending.is_empty() {
            self.pending.extend(self.registered.drain(..).rev());
        }
        self.pending.front().copied()
    }
    pub fn complete(&mut self, done: Finalizer) -> bool {
        if self.pending.front() != Some(&done) {
            return false;
        }
        self.pending.pop_front();
        true
    }
    pub fn discard_for_process_exit(&mut self) -> usize {
        let count = self.count();
        self.registered.clear();
        self.pending.clear();
        count
    }
}
