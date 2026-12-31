//! Per-runtime JNI references and pending exceptions. The attachment's
//! guest TLS address identifies the owner, even when the host reuses a thread.
use std::collections::HashMap;
#[derive(Default)]
pub struct Locals {
    owners: HashMap<u64, u64>,
    frames: HashMap<u64, Vec<Vec<u64>>>,
    pending: HashMap<u64, Exception>,
}
#[derive(Clone)]
pub struct Exception {
    pub class: String,
    pub message: Vec<u8>,
    pub identity: u64,
}
impl Locals {
    pub fn owner(&self, reference: u64) -> u64 {
        self.owners.get(&reference).copied().unwrap_or(0)
    }
    pub fn track(&mut self, thread: u64, reference: u64) {
        if thread == 0 || reference == 0 || self.owner(reference) == thread {
            return;
        }
        self.forget(reference);
        self.owners.insert(reference, thread);
        if let Some(frame) = self
            .frames
            .get_mut(&thread)
            .and_then(|frames| frames.last_mut())
        {
            frame.push(reference);
        }
    }
    pub fn forget(&mut self, reference: u64) {
        if let Some(thread) = self.owners.remove(&reference) {
            if let Some(frames) = self.frames.get_mut(&thread) {
                for frame in frames {
                    frame.retain(|&r| r != reference);
                }
            }
        }
    }
    /// Reserve guest local-reference bookkeeping. We support a bounded
    /// request, not an unlimited JVM heap or arbitrary class allocation.
    pub fn ensure(&mut self, thread: u64, count: u32) -> bool {
        if thread == 0 || count > 65_536 {
            return false;
        }
        if self.owners.try_reserve(count as usize).is_err() {
            return false;
        }
        self.frames
            .get_mut(&thread)
            .and_then(|frames| frames.last_mut())
            .is_none_or(|frame| frame.try_reserve(count as usize).is_ok())
    }
    pub fn push(&mut self, thread: u64, count: u32) -> bool {
        if !self.ensure(thread, count) {
            return false;
        }
        let frames = self.frames.entry(thread).or_default();
        let mut frame = Vec::new();
        if frames.len() >= 256 || frame.try_reserve_exact(count as usize).is_err() {
            return false;
        }
        frames.push(frame);
        true
    }
    pub fn pop(&mut self, thread: u64, keep: u64, copy: impl FnOnce(&[u64]) -> bool) -> bool {
        let Some(frames) = self.frames.get_mut(&thread) else {
            return false;
        };
        let Some(current) = frames.last() else {
            return false;
        };
        let preserve = current.contains(&keep);
        let release: Vec<_> = current.iter().copied().filter(|&r| r != keep).collect();
        if !copy(&release) {
            return false;
        }
        frames.pop();
        if let Some(parent) = frames.last_mut() {
            if preserve {
                parent.push(keep);
            }
        } else {
            self.frames.remove(&thread);
        }
        true
    }
    pub fn owned(&self, thread: u64) -> Vec<u64> {
        self.owners
            .iter()
            .filter_map(|(&r, &owner)| (owner == thread).then_some(r))
            .collect()
    }
    pub fn detach(&mut self, thread: u64) {
        if thread == 0 {
            *self = Self::default();
            return;
        }
        self.frames.remove(&thread);
        self.pending.remove(&thread);
        self.owners.retain(|_, owner| *owner != thread);
    }
    pub fn exception(&self, thread: u64) -> Option<&Exception> {
        self.pending.get(&thread)
    }
    pub fn throw(&mut self, thread: u64, exception: Exception) {
        self.pending.insert(thread, exception);
    }
    pub fn clear(&mut self, thread: u64) {
        self.pending.remove(&thread);
    }
    pub fn bind(&mut self, thread: u64, identity: u64) {
        if let Some(p) = self.pending.get_mut(&thread) {
            if p.identity == 0 {
                p.identity = identity;
            }
        }
    }
}
#[test]
fn frames_transfer_once_and_failures_leave_the_frame_live() {
    let mut l = Locals::default();
    assert!(!l.push(1, u32::MAX));
    assert!(l.push(1, 0));
    l.track(1, 10);
    assert!(l.push(1, 1));
    l.track(1, 20);
    l.track(1, 21);
    l.track(1, 22);
    l.forget(21);
    l.track(2, 21);
    assert!(!l.pop(1, 20, |_| false));
    assert!(l.pop(1, 20, |v| v == [22]));
    assert!(l.pop(1, 0, |v| v == [10, 20]));
    assert!(!l.pop(1, 0, |_| true));
    assert_eq!(l.owned(2), [21]);
}
#[test]
fn exception_lifetime_follows_attachment() {
    let mut l = Locals::default();
    l.throw(
        1,
        Exception {
            class: "java/lang/Exception".into(),
            message: b"bad".to_vec(),
            identity: 0,
        },
    );
    assert!(l.exception(2).is_none());
    l.bind(1, 5);
    l.bind(1, 7);
    assert_eq!(l.exception(1).unwrap().identity, 5);
    l.detach(1);
    assert!(l.exception(1).is_none());
}
