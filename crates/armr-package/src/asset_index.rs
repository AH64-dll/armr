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
        let p = p.trim_end_matches([' ', '.']);
        p.eq_ignore_ascii_case(ASSET_INDEX_NAME)
            || p.eq_ignore_ascii_case(crate::VIRTUAL_ASSET_INDEX_NAME)
            || p.eq_ignore_ascii_case(crate::VIRTUAL_ASSET_DATA_NAME)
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
        let count_full = self.entries.len() >= COUNT_CAP;
        let descriptor = stored.then_some(StoredAsset { length, crc });
        let mut disable = false;
        match self.entries.entry(key) {
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let (old, value) = entry.get_mut();
                if old != name {
                    disable = true;
                } else {
                    *value = descriptor;
                }
            }
            std::collections::btree_map::Entry::Vacant(entry) => {
                let cost = name
                    .len()
                    .saturating_add(entry.key().len())
                    .saturating_add(24);
                if count_full || self.bytes.saturating_add(cost) > ASSET_INDEX_CAP - 12 {
                    disable = true;
                } else {
                    self.bytes += cost;
                    entry.insert((name.into(), descriptor));
                }
            }
        }
        if disable {
            self.disable();
        }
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

#[cfg(test)]
impl AssetIndexBuilder {
    fn record_old_for_test(&mut self, path: &str, stored: bool, length: u64, crc: u32) {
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_matches_old_for_duplicate_alias_compressed_and_unicode() {
        let inputs = [
            ("assets/z.txt", true, 10u64, 1u32),
            ("assets/z.txt", false, 20, 2),
            ("assets/z.txt", true, 30, 3),
            ("assets/keep.txt", true, 40, 4),
            ("assets/\u{00dc}nicode/\u{6587}\u{4ef6}.bin", true, 50, 5),
            ("assets/keep.txt", true, 41, 6),
            ("assets/Keep.txt", false, 42, 7),
            ("assets/after-disable.txt", true, 43, 8),
        ];
        let mut old = AssetIndexBuilder::default();
        let mut new = AssetIndexBuilder::default();
        for (path, stored, length, crc) in inputs {
            old.record_old_for_test(path, stored, length, crc);
            new.record(path, stored, length, crc);
            assert_eq!(new.encode(), old.encode());
        }
        assert!(new.disabled);
        assert!(new.encode().is_none());
    }

    #[test]
    fn duplicate_record_at_byte_cap_updates_without_disabling() {
        let mut old = AssetIndexBuilder::default();
        let mut new = AssetIndexBuilder::default();
        old.record_old_for_test("assets/keep.bin", false, 1, 2);
        new.record("assets/keep.bin", false, 1, 2);
        old.bytes = ASSET_INDEX_CAP - 12;
        new.bytes = ASSET_INDEX_CAP - 12;
        old.record_old_for_test("assets/keep.bin", true, 11, 22);
        new.record("assets/keep.bin", true, 11, 22);
        assert!(!old.disabled && !new.disabled);
        assert_eq!(old.bytes, new.bytes);
        let old_entry = old
            .entries
            .get("keep.bin")
            .expect("old entry")
            .1
            .expect("old stored entry");
        let new_entry = new
            .entries
            .get("keep.bin")
            .expect("new entry")
            .1
            .expect("new stored entry");
        assert_eq!((old_entry.length, old_entry.crc), (11, 22));
        assert_eq!((new_entry.length, new_entry.crc), (11, 22));
    }

    #[test]
    fn new_key_at_byte_cap_and_case_alias_disable_and_clear() {
        let mut old = AssetIndexBuilder::default();
        let mut new = AssetIndexBuilder::default();
        old.record_old_for_test("assets/a.bin", true, 1, 2);
        new.record("assets/a.bin", true, 1, 2);
        old.bytes = ASSET_INDEX_CAP - 12;
        new.bytes = ASSET_INDEX_CAP - 12;
        old.record_old_for_test("assets/b.bin", true, 3, 4);
        new.record("assets/b.bin", true, 3, 4);
        assert!(old.disabled && new.disabled);
        assert!(old.entries.is_empty() && new.entries.is_empty());

        let mut alias_old = AssetIndexBuilder::default();
        let mut alias_new = AssetIndexBuilder::default();
        alias_old.record_old_for_test("assets/Name.bin", true, 1, 2);
        alias_new.record("assets/Name.bin", true, 1, 2);
        alias_old.record_old_for_test("assets/name.bin", true, 3, 4);
        alias_new.record("assets/name.bin", true, 3, 4);
        assert!(alias_old.disabled && alias_new.disabled);
        assert!(alias_old.entries.is_empty() && alias_new.entries.is_empty());
        assert_eq!(alias_old.encode(), alias_new.encode());
    }

    #[cfg(not(debug_assertions))]
    mod release_bench {
        use super::*;
        use std::time::Instant;

        struct Input {
            path: String,
            stored: bool,
            length: u64,
            crc: u32,
        }

        fn unique_inputs() -> Vec<Input> {
            (0u32..12_000)
                .map(|i| {
                    let path = if i % 7 == 0 {
                        format!("assets/\u{00dc}nicode/\u{6587}\u{4ef6}-{i}.bin")
                    } else if i % 5 == 0 {
                        format!("assets/mixed/dir-{}/{i}.dat", i % 31)
                    } else {
                        format!("assets/dir-{}/{i}.bin", i % 17)
                    };
                    Input {
                        path,
                        stored: i % 4 != 0,
                        length: u64::from(i) * 17 + 1,
                        crc: i.wrapping_mul(2_654_435_761),
                    }
                })
                .collect()
        }

        fn duplicate_heavy_inputs() -> Vec<Input> {
            (0u32..12_000)
                .map(|i| {
                    let key = i % 1_024;
                    let path = if key % 11 == 0 {
                        format!("assets/\u{00dc}nicode/\u{6587}\u{4ef6}-{key}.bin")
                    } else if key % 5 == 0 {
                        format!("assets/repeated/dir-{}/{key}.dat", key % 19)
                    } else {
                        format!("assets/repeated/{key}.bin")
                    };
                    Input {
                        path,
                        stored: (i + i / 1_024) % 3 != 0,
                        length: u64::from(i) * 31,
                        crc: key.wrapping_mul(2_654_435_761).wrapping_add(i),
                    }
                })
                .collect()
        }

        fn time_old(builder: &mut AssetIndexBuilder, inputs: &[Input]) -> u128 {
            let start = Instant::now();
            for input in inputs {
                builder.record_old_for_test(&input.path, input.stored, input.length, input.crc);
            }
            start.elapsed().as_nanos()
        }

        fn time_new(builder: &mut AssetIndexBuilder, inputs: &[Input]) -> u128 {
            let start = Instant::now();
            for input in inputs {
                builder.record(&input.path, input.stored, input.length, input.crc);
            }
            start.elapsed().as_nanos()
        }

        fn run_pair(inputs: &[Input], old_first: bool) -> (u128, u128) {
            let mut old = AssetIndexBuilder::default();
            let mut new = AssetIndexBuilder::default();
            let (old_ns, new_ns) = if old_first {
                let old_ns = time_old(&mut old, inputs);
                let new_ns = time_new(&mut new, inputs);
                (old_ns, new_ns)
            } else {
                let new_ns = time_new(&mut new, inputs);
                let old_ns = time_old(&mut old, inputs);
                (old_ns, new_ns)
            };
            let old_bytes = old.encode().expect("old workload stayed enabled");
            let new_bytes = new.encode().expect("new workload stayed enabled");
            assert!(old_bytes == new_bytes, "encoded receipts must be identical");
            (old_ns, new_ns)
        }

        fn median(samples: &[u128]) -> u128 {
            let mut sorted = samples.to_vec();
            sorted.sort_unstable();
            sorted[sorted.len() / 2]
        }

        fn bench_workload(label: &str, inputs: &[Input]) {
            assert_eq!(inputs.len(), 12_000);
            for warm in 0..3 {
                let _ = run_pair(inputs, warm % 2 == 0);
            }
            let mut old_samples = Vec::with_capacity(31);
            let mut new_samples = Vec::with_capacity(31);
            for sample in 0..31 {
                let (old_ns, new_ns) = run_pair(inputs, sample % 2 == 0);
                old_samples.push(old_ns);
                new_samples.push(new_ns);
            }
            let old_median = median(&old_samples);
            let new_median = median(&new_samples);
            println!(
                "ARMR_ASSET_INDEX_BENCH workload={label} trials=31 old_median_ns={old_median} new_median_ns={new_median} old_raw_ns={old_samples:?} new_raw_ns={new_samples:?}"
            );
        }

        #[test]
        #[ignore = "release-only paired asset-index record benchmark"]
        fn asset_index_record_benchmark() {
            let unique = unique_inputs();
            let duplicates = duplicate_heavy_inputs();
            bench_workload("unique", &unique);
            bench_workload("duplicate_heavy", &duplicates);
        }
    }
}
