//! JNI object arrays own references independently of the creating frame.
//! Share the initial snapshot across slots, including its modified UTF-8 bytes.
use super::reference::assignable;
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub struct Objects {
    arrays: HashMap<u64, Array>,
    held: HashMap<u64, usize>,
    released: Vec<u64>,
}
struct Array {
    descriptor: String,
    slots: Vec<Option<Arc<Element>>>,
}
#[derive(Debug)]
pub struct Element {
    pub class: bool,
    pub identity: u64,
    pub method: u64,
    pub ty: String,
    pub value: Vec<u8>,
}
fn compatible(descriptor: &str, value: Option<&Element>) -> bool {
    let Some(target) = descriptor.strip_prefix('[') else {
        return false;
    };
    if !(target.starts_with('[') || (target.starts_with('L') && target.ends_with(';'))) {
        return false;
    }
    value.is_none_or(|v| {
        v.identity != 0
            && !v.ty.is_empty()
            && assignable(if v.class { "java/lang/Class" } else { &v.ty }, target)
    })
}
impl Objects {
    pub fn create(&mut self, id: u64, ty: &str, len: usize, initial: Option<Element>) -> bool {
        if id == 0
            || len > 1 << 20
            || self.arrays.contains_key(&id)
            || !compatible(ty, initial.as_ref())
        {
            return false;
        }
        let mut slots = Vec::new();
        if slots.try_reserve_exact(len).is_err() {
            return false;
        }
        if let Some(v) = &initial {
            if len > 0 {
                *self.held.entry(v.identity).or_default() += len;
            }
        }
        slots.resize(len, initial.map(Arc::new));
        self.arrays.insert(
            id,
            Array {
                descriptor: ty.into(),
                slots,
            },
        );
        true
    }
    pub fn length(&self, id: u64, ty: Option<&str>) -> Option<usize> {
        let a = self.arrays.get(&id)?;
        ty.is_none_or(|t| t == a.descriptor)
            .then_some(a.slots.len())
    }
    pub fn get(&self, id: u64, index: usize) -> Option<Option<&Element>> {
        Some(self.arrays.get(&id)?.slots.get(index)?.as_deref())
    }
    pub fn set(&mut self, id: u64, index: usize, value: Option<Element>) -> bool {
        let Some(a) = self.arrays.get_mut(&id) else {
            return false;
        };
        if !compatible(&a.descriptor, value.as_ref()) {
            return false;
        }
        let Some(slot) = a.slots.get_mut(index) else {
            return false;
        };
        if let Some(v) = &value {
            *self.held.entry(v.identity).or_default() += 1;
        }
        if let Some(old) = std::mem::replace(slot, value.map(Arc::new)) {
            self.release(old.identity)
        }
        true
    }
    fn release(&mut self, id: u64) {
        if let Some(n) = self.held.get_mut(&id) {
            *n -= 1;
            if *n == 0 {
                self.held.remove(&id);
                self.released.push(id);
            }
        }
    }
    pub fn remove(&mut self, id: u64) {
        if id == 0 {
            *self = Self::default();
            return;
        }
        if let Some(a) = self.arrays.remove(&id) {
            for v in a.slots.into_iter().flatten() {
                self.release(v.identity)
            }
        }
    }
    pub fn retained(&self, id: u64) -> bool {
        self.held.contains_key(&id)
    }
    pub fn next_release(&mut self) -> u64 {
        self.released.pop().unwrap_or(0)
    }
    pub fn count(&self) -> usize {
        self.arrays.len()
    }
}

#[test]
fn references_survive_replacement_until_last_slot_is_gone() {
    let mut store = Objects::default();
    let item = |class| Element {
        class,
        identity: 11,
        method: 0,
        ty: "java/lang/String".into(),
        value: vec![0xc0, 0x80],
    };
    assert!(store.create(1, "[Ljava/lang/String;", 2, Some(item(false))));
    assert!(!store.set(1, 0, Some(item(true))));
    assert!(!store.set(1, 2, None));
    assert!(store.set(1, 0, None));
    assert_eq!(store.get(1, 1).unwrap().unwrap().value, [0xc0, 0x80]);
    assert!(store.retained(11));
    assert_eq!(store.next_release(), 0);
    store.remove(1);
    assert_eq!(store.next_release(), 11);
    assert!(!store.retained(11));
    assert!(!store.create(2, "[J", 2, None));
    assert!(!store.create(2, "[Ljava/lang/Class;", usize::MAX, None));
    assert!(store.create(2, "[Ljava/lang/Class;", 1, Some(item(true))));
}
