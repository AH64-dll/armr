//! One compatibility VM's native-entered object monitors. Native JNI resolves
//! live handles under its reference lock before enrollment, then releases that
//! lock before waiting here. An enrolled monitor retains the object identity
//! until the last owner/waiter leaves, independently of public JNI aliases.
use std::{
    collections::{HashMap, VecDeque},
    sync::{Condvar, Mutex},
    time::Duration,
};

pub const INVALID: i32 = 0;
pub const ACQUIRED: i32 = 1;
pub const WAITING: i32 = 2;
pub const LIMIT: i32 = 3;
pub const NOT_OWNER: i32 = 4;
const MAX_IDENTITIES: usize = 4096;
const MAX_WAITERS: usize = 256;

#[derive(Default)]
struct Entry {
    owner: u64,
    depth: u32,
    waiters: VecDeque<u64>,
}
impl Entry {
    fn empty(&self) -> bool {
        self.owner == 0 && self.waiters.is_empty()
    }
    fn take(&mut self, thread: u64) -> bool {
        if self.owner == 0 && self.waiters.front() == Some(&thread) {
            self.waiters.pop_front();
            self.owner = thread;
            self.depth = 1;
            true
        } else {
            false
        }
    }
}

#[derive(Default)]
pub struct Monitors {
    entries: Mutex<HashMap<u64, Entry>>,
    changed: Condvar,
}
impl Monitors {
    pub fn enter(&self, identity: u64, thread: u64) -> i32 {
        if identity == 0 || thread == 0 {
            return INVALID;
        }
        let mut entries = self.entries.lock().unwrap();
        if !entries.contains_key(&identity) {
            if entries.len() >= MAX_IDENTITIES || entries.try_reserve(1).is_err() {
                return LIMIT;
            }
            entries.insert(identity, Entry::default());
        }
        let entry = entries.get_mut(&identity).unwrap();
        if entry.owner == thread {
            if let Some(depth) = entry.depth.checked_add(1) {
                entry.depth = depth;
                return ACQUIRED;
            }
            return LIMIT;
        }
        if entry.empty() {
            entry.owner = thread;
            entry.depth = 1;
            return ACQUIRED;
        }
        if entry.waiters.contains(&thread) {
            return INVALID;
        }
        if entry.waiters.len() >= MAX_WAITERS || entry.waiters.try_reserve(1).is_err() {
            return LIMIT;
        }
        entry.waiters.push_back(thread);
        WAITING
    }

    /// Wait one finite interval; native caller checks real process cancellation
    /// between intervals. The global JNI reference mutex is never held here.
    pub fn wait(&self, identity: u64, thread: u64) -> i32 {
        let mut entries = self.entries.lock().unwrap();
        let Some(entry) = entries.get_mut(&identity) else {
            return INVALID;
        };
        if entry.take(thread) {
            return ACQUIRED;
        }
        if !entry.waiters.contains(&thread) {
            return INVALID;
        }
        let (mut entries, _) = self
            .changed
            .wait_timeout(entries, Duration::from_millis(10))
            .unwrap();
        match entries.get_mut(&identity) {
            Some(entry) if entry.waiters.contains(&thread) => {
                if entry.take(thread) {
                    ACQUIRED
                } else {
                    WAITING
                }
            }
            _ => INVALID,
        }
    }

    pub fn exit(&self, identity: u64, thread: u64) -> i32 {
        let mut entries = self.entries.lock().unwrap();
        let Some(entry) = entries.get_mut(&identity) else {
            return NOT_OWNER;
        };
        if thread == 0 || entry.owner != thread || entry.depth == 0 {
            return NOT_OWNER;
        }
        entry.depth -= 1;
        if entry.depth == 0 {
            entry.owner = 0;
            if entry.empty() {
                entries.remove(&identity);
            }
            self.changed.notify_all();
        }
        ACQUIRED
    }

    /// Used on terminal process cancellation. Also releases an acquisition
    /// which raced the cancellation check; no success is returned to guest.
    pub fn abandon(&self, identity: u64, thread: u64) -> bool {
        let mut entries = self.entries.lock().unwrap();
        let Some(entry) = entries.get_mut(&identity) else {
            return false;
        };
        if entry.owner == thread {
            entry.owner = 0;
            entry.depth = 0;
        } else if let Some(index) = entry.waiters.iter().position(|&t| t == thread) {
            entry.waiters.remove(index);
        } else {
            return false;
        }
        if entry.empty() {
            entries.remove(&identity);
        }
        self.changed.notify_all();
        true
    }

    /// A JNI attachment's native-entered monitors are released on detach.
    /// Return one affected identity for the normal JNI reclamation pipeline.
    pub fn detach_one(&self, thread: u64) -> u64 {
        if thread == 0 {
            return 0;
        }
        let mut entries = self.entries.lock().unwrap();
        let Some((&id, entry)) = entries
            .iter_mut()
            .find(|(_, entry)| entry.owner == thread || entry.waiters.contains(&thread))
        else {
            return 0;
        };
        if entry.owner == thread {
            entry.owner = 0;
            entry.depth = 0;
        }
        entry.waiters.retain(|&t| t != thread);
        if entry.empty() {
            entries.remove(&id);
        }
        self.changed.notify_all();
        id
    }
    pub fn retains(&self, identity: u64) -> bool {
        self.entries.lock().unwrap().contains_key(&identity)
    }
    pub fn empty(&self) -> bool {
        self.entries.lock().unwrap().is_empty()
    }
}
