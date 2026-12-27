//! Transactional RegisterNatives for guest AArch64 code only. Registration
//! is data: never call these addresses with the host ABI or give them to a JVM.
use crate::{
    abi::{method_signature, ReadGuest},
    dispatch::{cstr, DispatchError},
    vm::{Env, Error, Ref, ThreadKey, Vm},
};
use std::collections::BTreeMap;

pub const LIMIT: usize = 4096;
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct NativeHandle(u64);
#[derive(Debug)]
pub struct Binding<'a> {
    pub class: &'a str,
    pub name: &'a str,
    pub descriptor: &'a str,
    pub guest_pc: u64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindError {
    Vm(Error),
    Memory(DispatchError),
    BadCount,
    InvalidMethod,
    Duplicate,
    InvalidCode,
    Stale,
    Capacity,
}
#[derive(Debug)]
struct Entry {
    handle: NativeHandle,
    pc: u64,
    mapping_id: u64,
}
type Key = (String, String, String);
#[derive(Default)]
pub struct Natives {
    entries: BTreeMap<Key, Entry>,
}
/// Map identity must be nonzero and change whenever executable storage is
/// unmapped/reused. Read/write permission alone must not grant execution.
pub trait CodeMap {
    fn executable_identity(&self, aligned_guest_pc: u64) -> Option<u64>;
}

impl Natives {
    /// Each little-endian, 24-byte guest record contains two string pointers
    /// and a guest function pointer. A rejected batch leaves all old entries.
    pub fn register(
        &mut self,
        vm: &Vm,
        caller: (ThreadKey, Env),
        class: Ref,
        records: (u64, i32),
        mem: &impl ReadGuest,
        code: &impl CodeMap,
    ) -> Result<(), BindError> {
        let owner = vm
            .class_name(caller.0, caller.1, class)
            .map_err(BindError::Vm)?;
        let mut batch = BTreeMap::new();
        for (name, signature, target) in decode(records, mem, |pc| {
            code.executable_identity(pc)
                .filter(|id| *id != 0)
                .map(|id| (pc, id))
                .ok_or(BindError::InvalidCode)
        })? {
            let key = (owner.to_string(), name, signature);
            batch.insert(key, target);
        }
        let additions = batch
            .keys()
            .filter(|k| !self.entries.contains_key(*k))
            .count();
        if additions > LIMIT - self.entries.len() {
            return Err(BindError::Capacity);
        }
        // Allocate all handles before committing. Every replacement receives
        // a fresh ID so cached handles cannot call an obsolete target.
        let mut staged = Vec::with_capacity(batch.len());
        for (key, (pc, mapping_id)) in batch {
            staged.push((
                key,
                Entry {
                    pc,
                    mapping_id,
                    handle: NativeHandle(crate::vm::fresh().map_err(BindError::Vm)?),
                },
            ));
        }
        self.entries.extend(staged);
        Ok(())
    }
    pub fn find(&self, class: &str, name: &str, descriptor: &str) -> Option<NativeHandle> {
        // Bounded input avoids copying untrusted arbitrary-length metadata.
        if class.len() > 1024 || name.len() > 1024 || descriptor.len() > 1024 {
            return None;
        }
        self.entries
            .get(&(class.into(), name.into(), descriptor.into()))
            .map(|e| e.handle)
    }
    /// Recheck executable mapping on resolution. The session must hold the
    /// same mapping generation stable through actual guest dispatch.
    pub fn resolve(
        &self,
        handle: NativeHandle,
        code: &impl CodeMap,
    ) -> Result<Binding<'_>, BindError> {
        let ((class, name, descriptor), e) = self
            .entries
            .iter()
            .find(|(_, e)| e.handle == handle)
            .ok_or(BindError::Stale)?;
        if code.executable_identity(e.pc) != Some(e.mapping_id) {
            return Err(BindError::InvalidCode);
        }
        Ok(Binding {
            class,
            name,
            descriptor,
            guest_pc: e.pc,
        })
    }
    pub fn unregister(
        &mut self,
        vm: &Vm,
        caller: (ThreadKey, Env),
        class: Ref,
    ) -> Result<(), BindError> {
        let class = vm
            .class_name(caller.0, caller.1, class)
            .map_err(BindError::Vm)?;
        self.entries.retain(|(name, _, _), _| name != class);
        Ok(())
    }
}

/// Decode a bounded LP64 table in registration order. These addresses are
/// metadata only. Execution requires independent mapping checks by the caller.
pub fn read_records(
    records: (u64, i32),
    mem: &impl ReadGuest,
) -> Result<Vec<(String, String, u64)>, BindError> {
    decode(records, mem, Ok)
}

fn decode<T>(
    records: (u64, i32),
    mem: &impl ReadGuest,
    validate: impl Fn(u64) -> Result<T, BindError>,
) -> Result<Vec<(String, String, T)>, BindError> {
    let (table, count) = records;
    let total = usize::try_from(count)
        .ok()
        .filter(|n| *n <= LIMIT)
        .ok_or(BindError::BadCount)?;
    let mut batch = Vec::with_capacity(total);
    let mut seen = std::collections::BTreeSet::new();
    for index in 0..total {
        let at = table
            .checked_add((index * 24) as u64)
            .ok_or(BindError::Memory(DispatchError::BadAddress))?;
        let mut data = [0u8; 24];
        if table == 0 || at.checked_add(23).is_none() || !mem.read(at, &mut data) {
            return Err(BindError::Memory(DispatchError::BadAddress));
        }
        let word = |n: usize| u64::from_le_bytes(data[n..n + 8].try_into().expect("record layout"));
        let text = |a: u64| {
            String::from_utf8(cstr(mem, a, 1024).map_err(BindError::Memory)?)
                .map_err(|_| BindError::InvalidMethod)
        };
        let name = text(word(0))?;
        let signature = text(word(8))?;
        let pc = word(16);
        if name.is_empty()
            || name
                .bytes()
                .any(|v| matches!(v, b'.' | b';' | b'[' | b'/' | b'<' | b'>'))
            || method_signature(&signature, true).is_err()
        {
            return Err(BindError::InvalidMethod);
        }
        if pc == 0 || pc % 4 != 0 {
            return Err(BindError::InvalidCode);
        }
        let target = validate(pc)?;
        if !seen.insert((name.clone(), signature.clone())) {
            return Err(BindError::Duplicate);
        }
        batch.push((name, signature, target));
    }
    Ok(batch)
}
