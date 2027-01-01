use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const VIRTUAL_ASSET_INDEX_NAME: &str = ".armr-virtual-assets-v1";
pub const VIRTUAL_ASSET_DATA_NAME: &str = ".armr-virtual-assets-data-v1";

const INDEX_CAP: usize = 8 << 20;
const COUNT_CAP: usize = 65_536;
const MAX_PATH: usize = 4096;
const MAGIC: &[u8; 8] = b"ARMRVA01";
const HEADER: usize = 12;
const RECORD: usize = 17;

pub const VIRTUAL_ASSET_MEMBER_CAP: u64 = 512 << 20;

#[derive(Default)]
pub(crate) struct DirectorySpellings {
    children: HashMap<(u32, String), (String, u32)>,
}
impl DirectorySpellings {
    pub(crate) fn register(&mut self, path: &str, directory: bool) -> bool {
        let mut parent = 0;
        let mut components = path.split('/').peekable();
        while let Some(component) = components.next() {
            if !directory && components.peek().is_none() {
                break;
            }
            let key = (parent, component.to_lowercase());
            let count = self.children.len();
            match self.children.entry(key) {
                std::collections::hash_map::Entry::Occupied(e) => {
                    let (original, id) = e.get();
                    if original != component {
                        return false;
                    }
                    parent = *id;
                }
                std::collections::hash_map::Entry::Vacant(e) => {
                    if count >= COUNT_CAP {
                        return false;
                    }
                    parent = (count + 1) as u32;
                    e.insert((component.to_owned(), parent));
                }
            }
        }
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualAssetEntry {
    pub ordinal: u32,
    pub stored: bool,
    pub length: u64,
    pub crc: u32,
}

impl VirtualAssetEntry {
    pub fn backing_name(self) -> String {
        format!("{:08x}", self.ordinal)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VirtualAssetIndex {
    entries: BTreeMap<String, VirtualAssetEntry>,
}

fn valid_path_rest(rest: &str) -> bool {
    rest.len() <= MAX_PATH
        && !rest.contains('\\')
        && crate::relative_path_safe(rest)
        && rest.split('/').all(|component| component.len() <= 255)
}
fn valid_name(name: &str) -> bool {
    name.len() <= MAX_PATH
        && name
            .strip_prefix("assets/")
            .or_else(|| name.strip_prefix("res/"))
            .is_some_and(valid_path_rest)
}

fn valid_asset_directory(dir: &str) -> bool {
    !dir.is_empty()
        && "assets/".len().saturating_add(dir.len()).saturating_add(1) <= MAX_PATH
        && valid_path_rest(dir)
}

fn prefix_conflict(entries: &BTreeMap<String, VirtualAssetEntry>) -> bool {
    entries.keys().any(|key| {
        key.match_indices('/')
            .any(|(i, _)| entries.contains_key(&key[..i]))
    })
}

impl VirtualAssetIndex {
    pub fn new(input: BTreeMap<String, (bool, u64, u32)>) -> Option<Self> {
        if input.len() > COUNT_CAP {
            return None;
        }
        let mut entries = BTreeMap::new();
        let mut encoded_len = HEADER;
        let mut directories = DirectorySpellings::default();
        for (ordinal, (name, (stored, length, crc))) in input.into_iter().enumerate() {
            if !valid_name(&name)
                || length > VIRTUAL_ASSET_MEMBER_CAP
                || !directories.register(&name, false)
            {
                return None;
            }
            encoded_len = encoded_len.checked_add(RECORD.checked_add(name.len())?)?;
            if encoded_len > INDEX_CAP {
                return None;
            }
            entries.insert(
                name,
                VirtualAssetEntry {
                    ordinal: ordinal as u32,
                    stored,
                    length,
                    crc,
                },
            );
        }
        let index = Self { entries };
        (!prefix_conflict(&index.entries)).then_some(index)
    }

    pub fn encode(&self) -> Vec<u8> {
        let payload: usize = self.entries.keys().map(|name| RECORD + name.len()).sum();
        let mut out = Vec::with_capacity(HEADER + payload);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        for (name, entry) in &self.entries {
            out.extend_from_slice(&(name.len() as u32).to_le_bytes());
            out.push(entry.stored as u8);
            out.extend_from_slice(&entry.length.to_le_bytes());
            out.extend_from_slice(&entry.crc.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
        }
        out
    }

    pub fn parse(mut bytes: &[u8]) -> Option<Self> {
        if bytes.len() > INDEX_CAP {
            return None;
        }
        bytes = bytes.strip_prefix(MAGIC)?;
        let count = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
        bytes = bytes.get(4..)?;
        if count > COUNT_CAP {
            return None;
        }

        let mut raw = BTreeMap::new();
        let mut previous: Option<String> = None;
        for _ in 0..count {
            let head = bytes.get(..RECORD)?;
            let name_len = u32::from_le_bytes(head[..4].try_into().ok()?) as usize;
            let stored = match head[4] {
                0 => false,
                1 => true,
                _ => return None,
            };
            let length = u64::from_le_bytes(head[5..13].try_into().ok()?);
            let crc = u32::from_le_bytes(head[13..17].try_into().ok()?);
            bytes = bytes.get(RECORD..)?;

            let name_bytes = bytes.get(..name_len)?;
            let name = std::str::from_utf8(name_bytes).ok()?.to_owned();
            bytes = bytes.get(name_len..)?;

            if previous
                .as_deref()
                .is_some_and(|prev| prev >= name.as_str())
            {
                return None;
            }
            previous = Some(name.clone());
            if raw.insert(name, (stored, length, crc)).is_some() {
                return None;
            }
        }
        if !bytes.is_empty() {
            return None;
        }
        Self::new(raw)
    }

    pub fn get(&self, full_name: &str) -> Option<VirtualAssetEntry> {
        self.entries.get(full_name).copied()
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, VirtualAssetEntry)> + '_ {
        self.entries
            .iter()
            .map(|(name, entry)| (name.as_str(), *entry))
    }

    pub fn catalog(&self, directory: &str, include_dirs: bool) -> Option<Vec<String>> {
        let prefix = if directory.is_empty() {
            "assets/".to_owned()
        } else {
            if !valid_asset_directory(directory) {
                return None;
            }
            format!("assets/{directory}/")
        };

        let mut bytes = 0usize;
        let mut children = BTreeSet::new();
        for (name, _) in self.entries.range(prefix.clone()..) {
            if !name.starts_with(&prefix) {
                break;
            }
            let rest = &name[prefix.len()..];
            let child = match rest.split_once('/') {
                Some((child_dir, _)) if include_dirs => child_dir,
                Some(_) => continue,
                None => rest,
            };
            if !child.is_empty() && !children.contains(child) {
                bytes = bytes.checked_add(child.len())?;
                if children.len() >= 4096 || bytes > 1 << 20 {
                    return None;
                }
                children.insert(child.to_owned());
            }
        }
        Some(children.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(items: &[(&str, bool, u64, u32)]) -> Option<VirtualAssetIndex> {
        VirtualAssetIndex::new(
            items
                .iter()
                .map(|&(name, stored, length, crc)| (name.to_owned(), (stored, length, crc)))
                .collect(),
        )
    }

    fn raw(items: &[(&str, bool, u64, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(items.len() as u32).to_le_bytes());
        for &(name, stored, length, crc) in items {
            let bytes = name.as_bytes();
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.push(stored as u8);
            out.extend_from_slice(&length.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(bytes);
        }
        out
    }

    #[test]
    fn aliases_roundtrip_sorted() {
        let idx = index(&[
            ("assets/foo", false, 2, 0x22),
            ("assets/Foo", true, 1, 0x11),
            ("res/icon", true, 0, 0),
        ])
        .unwrap();
        let rows: Vec<_> = idx.entries().collect();
        assert_eq!(
            rows.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            vec!["assets/Foo", "assets/foo", "res/icon"]
        );
        assert_eq!(rows[0].1.ordinal, 0);
        assert_eq!(rows[0].1.backing_name(), "00000000");
        assert_eq!(rows[1].1.ordinal, 1);
        assert_eq!(rows[1].1.backing_name(), "00000001");
        assert_eq!(rows[2].1.backing_name(), "00000002");
        assert_eq!(rows[0].1.crc, 0x11);
        assert!(!rows[1].1.stored);
        assert!(idx.get("assets/FOO").is_none());
        assert_eq!(idx.get("assets/foo").unwrap().length, 2);
        assert_eq!(VirtualAssetIndex::parse(&idx.encode()).unwrap(), idx);
    }

    #[test]
    fn catalog_stored_compressed_and_case() {
        let idx = index(&[
            ("assets/root.txt", true, 1, 1),
            ("assets/tex/a.png", true, 2, 2),
            ("assets/tex/b.bin", false, 3, 3),
            ("assets/tex/sub/c", false, 4, 4),
            ("assets/Other/z", true, 5, 5),
            ("res/icon", true, 6, 6),
        ])
        .unwrap();
        assert_eq!(idx.catalog("", false).unwrap(), vec!["root.txt"]);
        assert_eq!(
            idx.catalog("", true).unwrap(),
            vec!["Other", "root.txt", "tex"]
        );
        assert_eq!(idx.catalog("tex", false).unwrap(), vec!["a.png", "b.bin"]);
        assert_eq!(
            idx.catalog("tex", true).unwrap(),
            vec!["a.png", "b.bin", "sub"]
        );
        assert_eq!(idx.catalog("tex/sub", false).unwrap(), vec!["c"]);
        assert_eq!(idx.catalog("Other", true).unwrap(), vec!["z"]);
        assert_eq!(idx.catalog("missing", true), Some(Vec::new()));
        assert!(idx.catalog("../tex", true).is_none());
    }

    #[test]
    fn duplicate_prefix_and_safe_names() {
        assert!(index(&[("assets/a", true, 1, 1), ("assets/a/b", true, 1, 1)]).is_none());
        assert!(index(&[("assets/Dir/a", true, 1, 1), ("assets/dir/b", true, 1, 1)]).is_none());
        assert!(index(&[("assets/too-large", true, VIRTUAL_ASSET_MEMBER_CAP + 1, 0)]).is_none());
        assert!(VirtualAssetIndex::parse(&raw(&[
            ("assets/a", true, 1, 1),
            ("assets/a", true, 1, 1)
        ]))
        .is_none());
        assert!(VirtualAssetIndex::parse(&raw(&[
            ("assets/b", true, 1, 1),
            ("assets/a", true, 1, 1)
        ]))
        .is_none());
        assert!(VirtualAssetIndex::parse(&raw(&[
            ("assets/a", true, 1, 1),
            ("assets/a/b", true, 1, 1)
        ]))
        .is_none());

        for bad in [
            "assets",
            "assets/",
            "assets//a",
            "assets/a/",
            "assets/../a",
            "assets/./a",
            "assets/a\\b",
            "assets/CON",
            "assets/con.txt",
            "assets/a:b",
            "assets/a ",
            "Assets/a",
            "lib/a",
            "res/",
            "res/..",
        ] {
            assert!(index(&[(bad, true, 0, 0)]).is_none(), "{bad}");
        }
        for good in [
            "assets/a",
            "assets/A.b-c_d+e",
            "assets/a b",
            "assets/.hidden",
            "res/icon.png",
            "res/.x",
            "res/drawable/icon.png",
            "assets/ملف/画像.bin",
        ] {
            assert!(index(&[(good, true, 0, 0)]).is_some(), "{good}");
        }
    }

    #[test]
    fn corrupt_streams() {
        let idx = index(&[("assets/a", true, 1, 1), ("assets/b", false, 2, 2)]).unwrap();
        let bytes = idx.encode();
        for cut in 0..bytes.len() {
            assert!(
                VirtualAssetIndex::parse(&bytes[..cut]).is_none(),
                "cut {cut}"
            );
        }
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(VirtualAssetIndex::parse(&trailing).is_none());
        let mut magic = bytes.clone();
        magic[0] ^= 1;
        assert!(VirtualAssetIndex::parse(&magic).is_none());
        let mut flag = bytes.clone();
        flag[16] = 2;
        assert!(VirtualAssetIndex::parse(&flag).is_none());
        assert!(VirtualAssetIndex::parse(&vec![0u8; INDEX_CAP + 1]).is_none());
    }

    #[test]
    fn caps() {
        let over_count: BTreeMap<_, _> = (0..=COUNT_CAP)
            .map(|i| (format!("assets/{i}"), (true, 0, 0)))
            .collect();
        assert!(VirtualAssetIndex::new(over_count).is_none());

        let base = format!("assets/{}", vec!["a".repeat(250); 16].join("/"));
        let mut over_size = BTreeMap::new();
        for i in 0..2100 {
            over_size.insert(format!("{base}/f{i:04}"), (true, 0, 0));
        }
        assert!(VirtualAssetIndex::new(over_size).is_none());

        let mut bad_count = raw(&[]);
        bad_count[8..12].copy_from_slice(&((COUNT_CAP + 1) as u32).to_le_bytes());
        assert!(VirtualAssetIndex::parse(&bad_count).is_none());
    }
}
