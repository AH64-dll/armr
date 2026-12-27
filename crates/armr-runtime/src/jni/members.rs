//! Stable jmethodID and jfieldID records. A table belongs to a single VM
//! and member kind. The declaring identity distinguishes JVM class loaders.
use crate::heap::{Heap, Kind};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

#[derive(Hash, Eq, PartialEq)]
pub struct Key {
    pub class: u64,
    pub name: Box<[u8]>,
    pub signature: Box<[u8]>,
    pub is_static: bool,
}
pub struct Member {
    pub key: Arc<Key>,
    pub class_name: Box<[u8]>,
    pub backend: u64,
}
#[derive(Default)]
pub struct Members {
    ids: HashMap<Arc<Key>, u64>,
    records: BTreeMap<u64, Member>,
}
impl Members {
    pub fn find(&self, key: &Key) -> Option<u64> {
        self.ids.get(key).copied()
    }
    pub fn intern(
        &mut self,
        heap: &Heap,
        key: Key,
        class_name: &[u8],
        backend: u64,
    ) -> Option<u64> {
        if let Some(id) = self.find(&key) {
            return Some(id);
        }
        if key.class == 0
            || class_name.is_empty()
            || key.name.is_empty()
            || key.signature.is_empty()
        {
            return None;
        }
        let key = Arc::new(key);
        let entry = Member {
            key: key.clone(),
            class_name: class_name.into(),
            backend,
        };
        let address = heap.write().alloc(8, 16, Kind::Zero, 0);
        if address == 0 {
            return None;
        }
        self.ids.insert(key, address);
        self.records.insert(address, entry);
        Some(address)
    }
    pub fn get(&self, id: u64) -> Option<&Member> {
        self.records.get(&id)
    }
    pub fn count(&self) -> usize {
        self.records.len()
    }
    pub fn first(&self) -> u64 {
        self.records.keys().next().copied().unwrap_or(0)
    }
    pub fn remove(&mut self, heap: &Heap, id: u64) -> bool {
        if !self.records.contains_key(&id) || heap.write().release(id, false).is_err() {
            return false;
        }
        if let Some(entry) = self.records.remove(&id) {
            self.ids.remove(&entry.key);
        }
        true
    }
}
#[test]
fn member_ids_use_class_staticness_name_and_signature() {
    let heap = Heap::new(0x10000, 8192, [0; 3]).unwrap();
    let mut table = Members::default();
    let key = |class, is_static, name: &[u8], sig: &[u8]| Key {
        class,
        is_static,
        name: name.into(),
        signature: sig.into(),
    };
    let first = table
        .intern(&heap, key(1, false, b"run", b"()V"), b"pkg/T", 42)
        .unwrap();
    assert_eq!(
        table.intern(&heap, key(1, false, b"run", b"()V"), b"Lpkg/T;", 0),
        Some(first)
    );
    assert_eq!(table.get(first).unwrap().backend, 42);
    for k in [
        key(1, true, b"run", b"()V"),
        key(1, false, b"run", b"(I)V"),
        key(1, false, b"other", b"()V"),
        key(2, false, b"run", b"()V"),
    ] {
        assert_ne!(table.intern(&heap, k, b"pkg/T", 0).unwrap(), first);
    }
    assert_eq!(table.count(), 5);
    assert!(table.remove(&heap, first));
    assert!(!table.remove(&heap, first));
    assert!(table.find(&key(1, false, b"run", b"()V")).is_none());
}
