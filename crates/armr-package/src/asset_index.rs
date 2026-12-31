//! Private import receipt for direct descriptors of originally STORED ZIP
//! assets. It is not an APK signature or a trust certificate. Older staged
//! payloads without it remain readable, but cannot prove a direct descriptor.
use std::collections::BTreeMap;
pub const ASSET_INDEX_NAME: &str = ".armr-asset-index-v1";
pub const ASSET_INDEX_CAP: usize = 8 << 20;
const COUNT_CAP: usize = 65_536;
const MAGIC: &[u8; 8] = b"ARMRAS01";

#[derive(Clone, Copy)]
pub struct StoredAsset {
    pub length: u64,
    pub crc: u32,
}

fn valid(name: &str) -> bool {
    name.len() <= 4096
        && !name.contains('\\')
        && crate::relative_path_safe(name)
        && name.split('/').all(|c| c.len() <= 255)
}

pub fn reserved_asset_index_path(path: &str) -> bool {
    path.split('/').next().is_some_and(|p| {
        p.trim_end_matches([' ', '.'])
            .eq_ignore_ascii_case(ASSET_INDEX_NAME)
    })
}

/// Track both stored and compressed winning members, including split and
/// duplicate handling. Ambiguous aliases or a too-large catalogue disable
/// descriptors rather than breaking otherwise readable game imports.
#[derive(Default)]
pub struct AssetIndexBuilder {
    entries: BTreeMap<String, (String, Option<StoredAsset>)>,
    bytes: usize,
    disabled: bool,
}
impl AssetIndexBuilder {
    pub fn record(&mut self, path: &str, stored: bool, length: u64, crc: u32) {
        if self.disabled {
            return;
        }
        let Some((root, name)) = path.split_once('/') else {
            return;
        };
        if !root.eq_ignore_ascii_case("assets") {
            return;
        }
        if root != "assets" || !valid(name) {
            self.disable();
            return;
        }
        let key = name.to_lowercase();
        if let Some((old, entry)) = self.entries.get_mut(&key) {
            if old != name {
                self.disable();
            } else {
                *entry = stored.then_some(StoredAsset { length, crc });
            }
            return;
        }
        let cost = name.len().saturating_add(key.len()).saturating_add(24);
        if self.entries.len() >= COUNT_CAP || self.bytes.saturating_add(cost) > ASSET_INDEX_CAP - 12
        {
            self.disable();
            return;
        }
        self.bytes += cost;
        self.entries.insert(
            key,
            (name.into(), stored.then_some(StoredAsset { length, crc })),
        );
    }
    pub fn invalidate(&mut self, path: &str) {
        if let Some((root, name)) = path.split_once('/') {
            if root.eq_ignore_ascii_case("assets") {
                if let Some((_, value)) = self.entries.get_mut(&name.to_lowercase()) {
                    *value = None;
                }
            }
        }
    }
    pub fn disable(&mut self) {
        self.entries.clear();
        self.disabled = true;
    }
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.disabled {
            return None;
        }
        let count = self.entries.values().filter(|(_, e)| e.is_some()).count();
        let mut out = Vec::with_capacity(12 + self.bytes);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(count as u32).to_le_bytes());
        for (name, entry) in self.entries.values() {
            let Some(entry) = entry else {
                continue;
            };
            out.extend_from_slice(&(name.len() as u32).to_le_bytes());
            out.extend_from_slice(&entry.length.to_le_bytes());
            out.extend_from_slice(&entry.crc.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
        }
        (out.len() <= ASSET_INDEX_CAP).then_some(out)
    }
}
#[derive(Default)]
pub struct AssetIndex(BTreeMap<String, StoredAsset>);
impl AssetIndex {
    pub fn parse(mut bytes: &[u8]) -> Option<Self> {
        if bytes.len() > ASSET_INDEX_CAP {
            return None;
        }
        bytes = bytes.strip_prefix(MAGIC)?;
        let count = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
        bytes = bytes.get(4..)?;
        if count > COUNT_CAP {
            return None;
        }
        let mut entries = BTreeMap::new();
        // Import receipts use canonical case-fold ordering, without aliases.
        let mut prev: Option<String> = None;
        for _ in 0..count {
            let h = bytes.get(..16)?;
            let len = u32::from_le_bytes(h[..4].try_into().ok()?) as usize;
            let length = u64::from_le_bytes(h[4..12].try_into().ok()?);
            let crc = u32::from_le_bytes(h[12..16].try_into().ok()?);
            let name = std::str::from_utf8(bytes.get(16..16usize.checked_add(len)?)?).ok()?;
            if !valid(name) {
                return None;
            }
            let key = name.to_lowercase();
            if prev.as_ref().is_some_and(|p| p >= &key) {
                return None;
            }
            prev = Some(key);
            entries.insert(name.to_owned(), StoredAsset { length, crc });
            bytes = bytes.get(16 + len..)?;
        }
        bytes.is_empty().then_some(Self(entries))
    }
    pub fn get(&self, name: &str) -> Option<StoredAsset> {
        self.0.get(name).copied()
    }
}
