//! Android LP64 pthread keys are 32 bits. Guest values and destructor addresses
//! remain opaque 64-bit quantities, never cast into host pointers/functions.
use super::Errno;
use std::collections::{BTreeMap, VecDeque};
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Destructor {
    pub function: u64,
    pub value: u64,
}
#[derive(Default)]
struct Thread {
    values: BTreeMap<u32, u64>,
    pending: VecDeque<Destructor>,
}
pub struct Threads {
    keys: Vec<Option<u64>>,
    threads: BTreeMap<u32, Thread>,
    next: Option<u32>,
}
impl Threads {
    /// Bound both guest keys and concurrent threads; resist allocation driven by a guest.
    pub fn new(max_keys: usize) -> Self {
        Self {
            keys: vec![None; max_keys.min(1024)],
            threads: BTreeMap::new(),
            next: Some(1),
        }
    }
    pub fn attach(&mut self) -> Result<u32, Errno> {
        if self.threads.len() >= 4096 {
            return Err(Errno::AGAIN);
        }
        let id = self.next.ok_or(Errno::AGAIN)?;
        self.next = id.checked_add(1);
        self.threads.insert(id, Thread::default());
        Ok(id)
    }
    pub fn attached(&self, id: u32) -> bool {
        self.threads.contains_key(&id)
    }
    /// No host callback is invoked here. Session must execute guest destructors on
    /// the guest CPU, or set process_exit=true for the _exit bypass.
    pub fn detach(&mut self, id: u32, process_exit: bool) -> Result<(), Errno> {
        let t = self.threads.get(&id).ok_or(Errno::INVAL)?;
        if !process_exit
            && (!t.pending.is_empty()
                || t.values
                    .keys()
                    .any(|&k| self.keys[k as usize].unwrap_or(0) != 0))
        {
            return Err(Errno::BUSY);
        }
        self.threads.remove(&id);
        Ok(())
    }
    pub fn create(&mut self, function: u64) -> Result<u32, Errno> {
        let i = self
            .keys
            .iter()
            .position(Option::is_none)
            .ok_or(Errno::AGAIN)?;
        self.keys[i] = Some(function);
        Ok(i as u32)
    }
    pub fn delete(&mut self, key: u32) -> Result<(), Errno> {
        self.keys
            .get_mut(key as usize)
            .and_then(Option::take)
            .ok_or(Errno::INVAL)?;
        for t in self.threads.values_mut() {
            t.values.remove(&key);
        }
        Ok(())
    }
    pub fn set(&mut self, id: u32, key: u32, value: u64) -> Result<(), Errno> {
        self.keys
            .get(key as usize)
            .copied()
            .flatten()
            .ok_or(Errno::INVAL)?;
        let t = self.threads.get_mut(&id).ok_or(Errno::INVAL)?;
        if value == 0 {
            t.values.remove(&key);
        } else {
            t.values.insert(key, value);
        }
        Ok(())
    }
    pub fn get(&self, id: u32, key: u32) -> u64 {
        self.threads
            .get(&id)
            .and_then(|t| t.values.get(&key))
            .copied()
            .unwrap_or(0)
    }
    /// Start a sorted destructor pass (or resume an incomplete pass). Clear
    /// values before returning, so callbacks may repopulate them for a later pass.
    pub fn drain(&mut self, id: u32) -> Result<Vec<Destructor>, Errno> {
        let t = self.threads.get_mut(&id).ok_or(Errno::INVAL)?;
        if t.pending.is_empty() {
            let mut calls = Vec::new();
            t.values.retain(|&k, v| {
                let function = self.keys[k as usize].unwrap_or(0);
                if function != 0 {
                    calls.push(Destructor {
                        function,
                        value: *v,
                    });
                    false
                } else {
                    true
                }
            });
            calls.sort_unstable();
            t.pending = calls.into();
        }
        Ok(t.pending.iter().copied().collect())
    }
    pub fn complete(&mut self, id: u32, call: Destructor) -> Result<(), Errno> {
        let t = self.threads.get_mut(&id).ok_or(Errno::INVAL)?;
        if t.pending.front() != Some(&call) {
            return Err(Errno::INVAL);
        }
        t.pending.pop_front();
        Ok(())
    }
}
impl Default for Threads {
    fn default() -> Self {
        Self::new(128)
    }
}
