//! Android LP64 pthread keys are 32 bits. Guest values and destructor addresses
//! remain opaque 64-bit quantities, never cast into host pointers/functions.
use super::{Errno, GuestMemory};
use armr_memory::{AddressSpace, MappingKey};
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
    storage: Option<(u64, MappingKey)>,
    in_call: bool,
    signal_mask: u64,
    signal_stack: Option<[u8; 24]>,
}
pub struct Threads {
    keys: Vec<Option<u64>>,
    threads: BTreeMap<u32, Thread>,
    next: Option<u32>,
    stack_guard: Option<u64>,
    global_guard: Option<(u64, MappingKey)>,
    owner: Option<MappingKey>,
}
impl Threads {
    /// Bound both guest keys and concurrent threads; resist allocation driven by a guest.
    pub fn new(max_keys: usize) -> Self {
        Self {
            keys: vec![None; max_keys.min(1024)],
            threads: BTreeMap::new(),
            next: Some(1),
            stack_guard: None,
            global_guard: None,
            owner: None,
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
    /// Initialize the one session stack guard outside any process-wide
    /// memory broker lock, before publishing per-thread storage.
    pub(crate) fn prepare_guard(&mut self) -> Result<(), Errno> {
        if self.stack_guard.is_some() {
            return Ok(());
        }
        for _ in 0..4 {
            let mut bits = [0; 8];
            armr_platform::entropy::fill(&mut bits).map_err(crate::fd::map_io)?;
            let v = u64::from_le_bytes(bits) & !0xff;
            if v != 0 {
                self.stack_guard = Some(v);
                return Ok(());
            }
        }
        Err(Errno::IO)
    }
    /// Host-owned global libc data symbol, never a callable import. The same
    /// per-session OS-random canary initializes both global and TP-relative
    /// stack protection. Bind this receipt to one guest address space.
    pub(crate) fn install_global_guard(
        &mut self,
        base: u64,
        mem: &mut AddressSpace,
    ) -> Result<u64, Errno> {
        use armr_memory::{Fault, Permissions};
        if base == 0 || base % 8 != 0 || base.checked_add(8).is_none() {
            return Err(Errno::INVAL);
        }
        if self.global_guard.is_some() {
            return Err(Errno::BUSY);
        }
        if self.owner.as_ref().is_some_and(|key| !key.belongs_to(mem)) {
            return Err(Errno::FAULT);
        }
        self.prepare_guard()?;
        let value = self.stack_guard.ok_or(Errno::IO)?;
        mem.map(base, 8, Permissions::R, &value.to_le_bytes())
            .map_err(|e| match e {
                Fault::Overlap => Errno::BUSY,
                Fault::Limit | Fault::Exhausted => Errno::AGAIN,
                Fault::Invalid | Fault::Overflow => Errno::INVAL,
                _ => Errno::FAULT,
            })?;
        let key = mem.mapping_key(base, 8).map_err(|_| Errno::FAULT)?;
        if self.owner.is_none() {
            self.owner = Some(key.clone());
        }
        self.global_guard = Some((base, key));
        Ok(base)
    }
    pub(crate) fn global_guard_address(&self, mem: &AddressSpace) -> Result<u64, Errno> {
        let (base, key) = self.global_guard.as_ref().ok_or(Errno::INVAL)?;
        if !key.matches(mem, *base, 8)
            || mem.permissions(*base, 8) != Ok(armr_memory::Permissions::R)
        {
            return Err(Errno::FAULT);
        }
        let mut actual = [0; 8];
        mem.read(*base, &mut actual).map_err(|_| Errno::FAULT)?;
        if u64::from_le_bytes(actual) != self.stack_guard.ok_or(Errno::IO)? {
            return Err(Errno::FAULT);
        }
        Ok(*base)
    }
    /// Attach a caller-owned, pinned 64-byte guest allocation. Session must keep
    /// this range mapped RW and prohibit rebinding until thread detach.
    pub(crate) fn attach_at(&mut self, addr: u64, mem: &mut AddressSpace) -> Result<u32, Errno> {
        if addr == 0 || addr % 8 != 0 {
            return Err(Errno::INVAL);
        }
        let end = addr.checked_add(64).ok_or(Errno::FAULT)?;
        if self
            .owner
            .as_ref()
            .is_some_and(|owner| !owner.belongs_to(mem))
        {
            return Err(Errno::FAULT);
        }
        if self.global_guard.is_some() {
            self.global_guard_address(mem)?;
        }
        let allocation = mem.mapping_key(addr, 64).map_err(|_| Errno::FAULT)?;
        if self
            .threads
            .values()
            .filter_map(|t| t.storage.as_ref())
            .any(|(s, _)| *s < end && addr < s + 64)
        {
            return Err(Errno::BUSY);
        }
        let mut block = [0; 64];
        GuestMemory::read(mem, addr, &mut block)?;
        GuestMemory::check_write(mem, addr, 64)?;
        let guard = self.stack_guard.ok_or(Errno::IO)?;
        let id = self.attach()?;
        block[..4].fill(0);
        block[40..48].copy_from_slice(&guard.to_le_bytes());
        if let Err(e) = GuestMemory::write(mem, addr, &block) {
            self.threads.remove(&id);
            return Err(e);
        }
        if self.owner.is_none() {
            self.owner = Some(allocation.clone());
        }
        self.threads.get_mut(&id).unwrap().storage = Some((addr, allocation));
        Ok(id)
    }
    pub fn storage(&self, id: u32) -> Option<u64> {
        self.threads
            .get(&id)
            .and_then(|t| t.storage.as_ref().map(|s| s.0))
    }
    pub(crate) fn begin_call(
        &mut self,
        id: u32,
    ) -> Result<(u64, MappingKey), crate::DispatchError> {
        let t = self
            .threads
            .get_mut(&id)
            .ok_or(crate::DispatchError::UnattachedThread)?;
        if t.in_call {
            return Err(crate::DispatchError::ThreadBusy);
        }
        let s = t
            .storage
            .clone()
            .ok_or(crate::DispatchError::InvalidThreadStorage)?;
        t.in_call = true;
        Ok(s)
    }
    pub(crate) fn end_call(&mut self, id: u32) {
        if let Some(t) = self.threads.get_mut(&id) {
            t.in_call = false;
        }
    }
    pub(crate) fn has_storage(&self, ptr: u64) -> bool {
        ptr != 0
            && self
                .threads
                .values()
                .any(|t| t.storage.as_ref().is_some_and(|s| s.0 == ptr))
    }
    pub(crate) fn storage_matches(&self, ptr: u64, mem: &AddressSpace) -> bool {
        ptr != 0
            && self.threads.values().any(|t| {
                t.storage.as_ref().is_some_and(|(addr, key)| {
                    *addr == ptr && key.matches(mem, ptr, 64) && mem.check_write(ptr, 64).is_ok()
                })
            })
    }
    pub(crate) fn signal_mask(&self, id: u32) -> Result<u64, Errno> {
        self.threads
            .get(&id)
            .map(|t| t.signal_mask)
            .ok_or(Errno::INVAL)
    }
    pub(crate) fn set_signal_mask(&mut self, id: u32, mask: u64) -> Result<(), Errno> {
        self.threads.get_mut(&id).ok_or(Errno::INVAL)?.signal_mask = mask;
        Ok(())
    }
    pub(crate) fn signal_stack(&self, id: u32) -> Result<Option<[u8; 24]>, Errno> {
        self.threads
            .get(&id)
            .map(|t| t.signal_stack)
            .ok_or(Errno::INVAL)
    }
    pub(crate) fn set_signal_stack(
        &mut self,
        id: u32,
        stack: Option<[u8; 24]>,
    ) -> Result<(), Errno> {
        self.threads.get_mut(&id).ok_or(Errno::INVAL)?.signal_stack = stack;
        Ok(())
    }
    pub fn attached(&self, id: u32) -> bool {
        self.threads.contains_key(&id)
    }
    /// No host callback is invoked here. Session must execute guest destructors on
    /// the guest CPU, or set process_exit=true for the _exit bypass.
    pub(crate) fn check_detach(&self, id: u32, process_exit: bool) -> Result<(), Errno> {
        let t = self.threads.get(&id).ok_or(Errno::INVAL)?;
        if t.in_call {
            return Err(Errno::BUSY);
        }
        if !process_exit
            && (!t.pending.is_empty()
                || t.values
                    .keys()
                    .any(|&k| self.keys[k as usize].unwrap_or(0) != 0))
        {
            return Err(Errno::BUSY);
        }
        Ok(())
    }
    pub(crate) fn receipt(&self, id: u32) -> Result<(u64, MappingKey), Errno> {
        self.threads
            .get(&id)
            .and_then(|t| t.storage.clone())
            .ok_or(Errno::FAULT)
    }
    /// Low-level detach for registry-only fixtures. Real threads with mapped
    /// storage must instead use Services::detach_* so their pinned objects
    /// cannot be orphaned by bypassing runtime cleanup.
    pub fn detach(&mut self, id: u32, process_exit: bool) -> Result<(), Errno> {
        self.check_detach(id, process_exit)?;
        if self.receipt(id).is_ok() {
            return Err(Errno::BUSY);
        }
        self.finish_detach(id, process_exit)
    }
    pub(crate) fn finish_detach(&mut self, id: u32, process_exit: bool) -> Result<(), Errno> {
        self.check_detach(id, process_exit)?;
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
