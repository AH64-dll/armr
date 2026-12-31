//! Class metadata belongs to a handle. Mutable Java text belongs to the
//! underlying object and survives through both handle and array aliases.
use super::handles::{Entry, Handles, GLOBAL_OBJECT, LOCAL_OBJECT};
use std::collections::HashMap;

#[derive(Clone)]
pub struct Payload {
    pub method: u64,
    pub name: Box<[u8]>,
}
#[derive(Default)]
pub struct Store {
    pub(crate) audio_tracks: super::audio_track::Tracks,
    pub(crate) geometry_values: HashMap<u64, super::value_geometry::Value>,
    pub(crate) direct: HashMap<u64, super::direct::Buffer>,
    pub(crate) assets: super::assets::State,
    pub strings: super::strings::Copies,
    pub events: HashMap<u64, super::motion_event::Event>,
    pub(crate) intent_data: super::intent_data::OwnedData,
    pub(crate) intent_filters: super::intent_filter::Filters,
    pub(crate) bundles: std::sync::Mutex<super::bundle::Bundles>,
    pub preferences: std::sync::Mutex<super::preferences::Preferences>,
    /// Per-VM launch identity, never a host account or a global default.
    pub(super) package: super::context_dir::Package,
    pub(crate) manifest: super::package_info::ManifestCache,
    pub(crate) resources: super::resources::ResourceCache,
    /// Actual logical display geometry, scoped to an active VM owner, never
    /// desktop monitor dimensions or a guest-selected EGL backbuffer size.
    pub(super) resource_viewport: Option<(u32, u32)>,
    pub(crate) dex_metadata: super::dex_types::DexCache,
    /// Finite local singleton identities and one current Thread per live
    /// attachment; handles are independently allocated/pinned JNI aliases.
    pub(crate) static_objects: HashMap<&'static str, u64>,
    pub(crate) current_threads: HashMap<u64, u64>,
    pub handles: Handles<Payload>,
    values: HashMap<u64, Vec<u8>>,
}
impl Store {
    pub(crate) fn set_resource_viewport(&mut self, width: u32, height: u32) -> bool {
        if (width, height) == (0, 0) {
            self.resource_viewport = None;
            return true;
        }
        if crate::configuration_abi::orientation(width, height).is_none() {
            return false;
        };
        if self.package.name().is_none() {
            return false;
        }
        self.resource_viewport = Some((width, height));
        true
    }
    pub fn configure_package(&mut self, value: &[u8]) -> bool {
        if let Err(reason) = super::resources::launch_locale() {
            eprintln!("ARMR_RESOURCE_LOCALE unavailable: {reason}");
            return false;
        }
        if !self.package.configure(value) {
            return false;
        }
        self.manifest = Default::default();
        self.resources = Default::default();
        self.resource_viewport = None;
        self.dex_metadata = Default::default();
        self.preferences = Default::default();
        true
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
        self.audio_tracks.discard(id);
        self.geometry_values.remove(&id);
        self.direct.remove(&id);
        self.assets.discard(id);
        self.values.remove(&id);
        self.events.remove(&id);
        self.intent_data.discard(id);
        self.intent_filters.discard(id);
        self.bundles.get_mut().unwrap().discard(id);
        self.preferences.get_mut().unwrap().discard(id);
        true
    }
    pub fn reset(&mut self) -> bool {
        if !self.handles.reset() {
            return false;
        }
        self.package = Default::default();
        self.manifest = Default::default();
        self.resources = Default::default();
        self.resource_viewport = None;
        self.dex_metadata = Default::default();
        self.static_objects.clear();
        self.current_threads.clear();
        self.audio_tracks.clear();
        self.geometry_values.clear();
        self.direct.clear();
        self.assets = Default::default();
        self.values.clear();
        self.events.clear();
        self.intent_data = Default::default();
        self.intent_filters = Default::default();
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
