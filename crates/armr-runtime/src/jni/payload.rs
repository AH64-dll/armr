//! Class metadata belongs to a handle. Mutable Java text belongs to the
//! underlying object and survives through both handle and array aliases.
use super::handles::{Entry, Handles, GLOBAL_OBJECT, LOCAL_OBJECT};
use std::collections::HashMap;

pub struct Payload {
    pub method: u64,
    pub name: Box<[u8]>,
}
#[derive(Default)]
pub struct Store {
    pub strings: super::strings::Copies,
    pub events: HashMap<u64, super::motion_event::Event>,
    pub(crate) bundles: std::sync::Mutex<super::bundle::Bundles>,
    pub preferences: std::sync::Mutex<super::preferences::Preferences>,
    /// Per-VM launch identity, never a host account or a global default.
    pub(super) package: super::context_dir::Package,
    pub handles: Handles<Payload>,
    values: HashMap<u64, Vec<u8>>,
}
impl Store {
    pub fn configure_package(&mut self, value: &[u8]) -> bool {
        self.package.configure(value)
    }
    pub fn put(
        &mut self,
        kind: usize,
        address: u64,
        entry: Entry<Payload>,
        value: &[u8],
    ) -> Option<u64> {
        let name = if matches!(kind, LOCAL_OBJECT | GLOBAL_OBJECT) {
            &[][..]
        } else {
            &entry.payload.name[..]
        };
        let name = name.to_vec();
        let id = self.handles.insert(kind, address, name, entry)?;
        if matches!(kind, LOCAL_OBJECT | GLOBAL_OBJECT) {
            self.values.entry(id).or_insert_with(|| value.to_vec());
        }
        Some(id)
    }
    pub fn text(&self, id: u64) -> &[u8] {
        self.values.get(&id).map_or(&[], Vec::as_slice)
    }
    pub fn write(&mut self, address: u64, op: u32, bytes: &[u8]) -> bool {
        let Some(id) = [LOCAL_OBJECT, GLOBAL_OBJECT]
            .iter()
            .find_map(|&k| self.handles.get(k, address).map(|v| v.identity))
        else {
            return false;
        };
        let Some(text) = self.values.get_mut(&id) else {
            return false;
        };
        if op > 2 || text.try_reserve(bytes.len().saturating_add(1)).is_err() {
            return false;
        }
        match op {
            0 => text.clear(),
            2 if !text.is_empty() => text.push(b'|'),
            _ => {}
        }
        text.extend_from_slice(bytes);
        true
    }
    pub fn reclaim(&mut self, id: u64) -> bool {
        if self.handles.live(id) {
            return false;
        }
        self.values.remove(&id);
        self.events.remove(&id);
        self.bundles.get_mut().unwrap().discard(id);
        self.preferences.get_mut().unwrap().discard(id);
        true
    }
    pub fn reset(&mut self) -> bool {
        if !self.handles.reset() {
            return false;
        }
        self.package = Default::default();
        self.values.clear();
        self.events.clear();
        self.bundles = Default::default();
        self.preferences = Default::default();
        true
    }
}
#[test]
fn alias_writes_survive_an_array_only_interval() {
    let mut s = Store::default();
    let input = || Entry {
        identity: 10,
        backend: 0,
        payload: Payload {
            method: 0,
            name: b"T".as_slice().into(),
        },
    };
    assert_eq!(s.put(LOCAL_OBJECT, 10, input(), b"initial"), Some(10));
    assert_eq!(s.put(GLOBAL_OBJECT, 20, input(), b"ignored"), Some(10));
    assert!(s.write(20, 0, b"first"));
    assert!(s.write(10, 2, b"second"));
    assert!(!s.reclaim(10));
    assert!(s.handles.remove(LOCAL_OBJECT, 10, true));
    assert!(s.handles.remove(GLOBAL_OBJECT, 20, false));
    assert_eq!(s.put(LOCAL_OBJECT, 30, input(), b"initial"), Some(10));
    assert_eq!(s.text(10), b"first|second");
    assert!(s.handles.remove(LOCAL_OBJECT, 30, true));
    assert!(s.reclaim(10));
    assert!(!s.write(30, 1, b"stale"));
    assert_eq!(s.text(10), b"");
}
