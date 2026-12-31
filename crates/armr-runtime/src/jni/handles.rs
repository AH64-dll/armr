//! Reference ownership for one JavaVM. The host holds its JNI lock for each
//! operation. Compatibility classes use one loader. A real JVM supplies its
//! own class identities and can load the same name more than once.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const LOCAL_CLASS: usize = 0;
pub const LOCAL_OBJECT: usize = 1;
pub const GLOBAL_CLASS: usize = 2;
pub const GLOBAL_OBJECT: usize = 3;

pub struct Entry<T> {
    pub identity: u64,
    pub backend: u64,
    pub payload: T,
}
pub struct Handles<T> {
    // Ordered keys allow teardown to consume entries without rescanning
    // empty hash buckets at each step.
    tables: [BTreeMap<u64, Entry<T>>; 4],
    classes: HashMap<Vec<u8>, u64>,
    aliases: HashMap<u64, usize>,
    deleted_classes: HashSet<u64>,
    weak_handles: HashSet<u64>,
    pinned: BTreeSet<u64>,
}
impl<T> Default for Handles<T> {
    fn default() -> Self {
        Self {
            tables: Default::default(),
            classes: HashMap::new(),
            aliases: HashMap::new(),
            deleted_classes: HashSet::new(),
            weak_handles: HashSet::new(),
            pinned: BTreeSet::new(),
        }
    }
}
impl<T> Handles<T> {
    pub fn insert(
        &mut self,
        kind: usize,
        address: u64,
        name: impl AsRef<[u8]>,
        mut entry: Entry<T>,
    ) -> Option<u64> {
        if address == 0
            || entry.identity == 0
            || kind >= 4
            || self.tables.iter().any(|t| t.contains_key(&address))
        {
            return None;
        }
        if matches!(kind, LOCAL_CLASS | GLOBAL_CLASS) && entry.backend == 0 {
            // Modified UTF-8 need not be valid UTF-8. Only descriptor
            // punctuation is ASCII, so preserve the rest byte for byte.
            let name = name.as_ref();
            let name = name
                .strip_prefix(b"L")
                .and_then(|s| s.strip_suffix(b";"))
                .unwrap_or(name);
            let name = name
                .iter()
                .map(|&b| if b == b'.' { b'/' } else { b })
                .collect();
            entry.identity = *self.classes.entry(name).or_insert(entry.identity);
        }
        let id = entry.identity;
        if matches!(kind, LOCAL_OBJECT | GLOBAL_OBJECT) {
            *self.aliases.entry(id).or_default() += 1;
        }
        // A recovered inline class takes ownership of its old block again.
        if self.deleted_classes.remove(&address) {
            self.pinned.remove(&address);
        }
        self.tables[kind].insert(address, entry);
        Some(id)
    }
    pub fn get(&self, kind: usize, address: u64) -> Option<&Entry<T>> {
        self.tables.get(kind)?.get(&address)
    }
    pub fn clear_backend(&mut self, kind: usize, address: u64) {
        if let Some(entry) = self.tables.get_mut(kind).and_then(|t| t.get_mut(&address)) {
            entry.backend = 0;
        }
    }
    pub fn ref_type(&self, address: u64, owned: bool) -> u32 {
        if owned && self.tables[..2].iter().any(|t| t.contains_key(&address)) {
            1
        } else if self.tables[2..].iter().any(|t| t.contains_key(&address)) {
            if self.weak_handles.contains(&address) {
                3
            } else {
                2
            }
        } else {
            0
        }
    }
    pub fn mark_weak(&mut self, address: u64) {
        debug_assert_eq!(self.ref_type(address, false), 2);
        self.weak_handles.insert(address);
    }
    pub fn resolve(&self, address: u64, owned: bool) -> Option<&Entry<T>> {
        self.tables
            .iter()
            .skip(if owned { 0 } else { 2 })
            .find_map(|t| t.get(&address))
    }
    pub fn remove(&mut self, kind: usize, address: u64, pin: bool) -> bool {
        let Some(entry) = self.tables.get_mut(kind).and_then(|t| t.remove(&address)) else {
            return false;
        };
        self.weak_handles.remove(&address);
        if kind == LOCAL_CLASS {
            self.deleted_classes.insert(address);
        }
        if pin && kind <= LOCAL_OBJECT {
            self.pinned.insert(address);
        }
        if matches!(kind, LOCAL_OBJECT | GLOBAL_OBJECT) {
            if let Some(n) = self.aliases.get_mut(&entry.identity) {
                *n -= 1;
                if *n == 0 {
                    self.aliases.remove(&entry.identity);
                }
            }
        }
        true
    }
    pub fn live(&self, id: u64) -> bool {
        self.aliases.contains_key(&id)
    }
    pub fn deleted(&self, address: u64) -> bool {
        self.deleted_classes.contains(&address)
    }
    pub fn count(&self, kind: usize) -> usize {
        self.tables.get(kind).map_or(0, BTreeMap::len)
    }
    pub fn first(&self, kind: usize) -> u64 {
        self.tables
            .get(kind)
            .and_then(|t| t.keys().next().copied())
            .unwrap_or(0)
    }
    pub fn find_object(&self, predicate: impl Fn(&T) -> bool) -> Option<&Entry<T>> {
        [LOCAL_OBJECT, GLOBAL_OBJECT]
            .into_iter()
            .flat_map(|k| self.tables[k].values())
            .find(|e| predicate(&e.payload))
    }
    pub fn pinned(&self) -> u64 {
        self.pinned.last().copied().unwrap_or(0)
    }
    pub fn unpin(&mut self, address: u64) -> bool {
        if self.pinned() != address || address == 0 {
            return false;
        }
        self.pinned.pop_last();
        true
    }
    pub fn reset(&mut self) -> bool {
        if !self.pinned.is_empty() || self.tables.iter().any(|t| !t.is_empty()) {
            return false;
        }
        *self = Self::default();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(identity: u64, backend: u64) -> Entry<()> {
        Entry {
            identity,
            backend,
            payload: (),
        }
    }
    #[test]
    fn loader_identity_survives_last_handle_until_shutdown() {
        let mut h = Handles::default();
        assert_eq!(h.insert(LOCAL_CLASS, 1, "a/B", item(1, 0)), Some(1));
        assert!(h.remove(LOCAL_CLASS, 1, true));
        assert!(h.deleted(1));
        assert_eq!(h.insert(LOCAL_CLASS, 2, "La/B;", item(2, 0)), Some(1));
        assert_eq!(h.insert(GLOBAL_CLASS, 3, "a.B", item(3, 0)), Some(1));
        assert_eq!(h.insert(LOCAL_CLASS, 4, "a/B", item(4, 99)), Some(4));
        assert!(!h.reset());
        for (k, a) in [(LOCAL_CLASS, 2), (GLOBAL_CLASS, 3), (LOCAL_CLASS, 4)] {
            assert!(h.remove(k, a, false));
        }
        assert!(!h.reset());
        assert!(h.unpin(1));
        assert!(h.reset());
        assert_eq!(h.insert(LOCAL_CLASS, 5, "a/B", item(5, 0)), Some(5));
    }
    #[test]
    fn recovered_class_has_one_owner_even_with_modified_utf8() {
        let mut h = Handles::default();
        for _ in 0..2 {
            assert_eq!(
                h.insert(LOCAL_CLASS, 7, b"pkg/\xed\xa0\x80", item(7, 0)),
                Some(7)
            );
            assert!(!h.deleted(7));
            assert_eq!(h.pinned(), 0);
            assert!(h.remove(LOCAL_CLASS, 7, true));
        }
        assert!(h.unpin(7));
        assert!(h.reset());
    }
    #[test]
    fn aliases_respect_attachment_and_last_release() {
        let mut h = Handles::default();
        assert_eq!(h.insert(LOCAL_OBJECT, 10, "T", item(10, 0)), Some(10));
        assert!(h.resolve(10, false).is_none());
        assert_eq!(h.resolve(10, true).unwrap().identity, 10);
        assert!(h.insert(GLOBAL_OBJECT, 10, "T", item(10, 0)).is_none());
        assert!(h.insert(GLOBAL_OBJECT, 11, "T", item(10, 0)).is_some());
        assert!(h.remove(LOCAL_OBJECT, 10, true));
        assert!(h.live(10));
        assert_eq!(h.resolve(11, false).unwrap().identity, 10);
        assert!(h.remove(GLOBAL_OBJECT, 11, false));
        assert!(!h.live(10));
    }
}
