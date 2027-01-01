use super::relative_path_safe;
use armr_types::{ArmrError, ErrorKind, Result};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub enum Abi {
    Arm64,
    ArmV7,
    X86_64,
    X86,
    Other,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ArchiveKind {
    Apk,
    SplitBundle,
    OtherZip,
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ArchiveInfo {
    pub kind: ArchiveKind,
    pub entries: usize,
    pub abis: BTreeSet<Abi>,
    pub has_manifest: bool,
    pub has_dex: bool,
    pub nested_apks: Vec<String>,
    pub advertised_unpacked_bytes: u64,
}
#[derive(Debug, Clone, Copy)]
pub struct InspectionLimits {
    pub max_entries: usize,
    pub max_central_bytes: usize,
    pub max_advertised_unpacked_bytes: u64,
}
impl Default for InspectionLimits {
    fn default() -> Self {
        Self {
            max_entries: 65_535,
            max_central_bytes: 32 * 1024 * 1024,
            max_advertised_unpacked_bytes: 16 * 1024 * 1024 * 1024,
        }
    }
}
fn malformed(msg: &str) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, msg)
}
fn unsupported(msg: &str) -> ArmrError {
    ArmrError::new(ErrorKind::Unsupported, msg)
}
fn read16(v: &[u8], o: usize) -> Result<u16> {
    let a = v
        .get(
            o..o.checked_add(2)
                .ok_or_else(|| malformed("integer overflow"))?,
        )
        .ok_or_else(|| malformed("truncated ZIP field"))?;
    Ok(u16::from_le_bytes(a.try_into().unwrap()))
}
fn read32(v: &[u8], o: usize) -> Result<u32> {
    let a = v
        .get(
            o..o.checked_add(4)
                .ok_or_else(|| malformed("integer overflow"))?,
        )
        .ok_or_else(|| malformed("truncated ZIP field"))?;
    Ok(u32::from_le_bytes(a.try_into().unwrap()))
}
/// Canonical root DEX names used by ordinary APK/multidex packaging.
/// A directory, nested asset, or renamed payload is not a root DEX file.
pub fn is_dex_file_name(name: &str) -> bool {
    name == "classes.dex"
        || name
            .strip_prefix("classes")
            .and_then(|s| s.strip_suffix(".dex"))
            .is_some_and(|n| {
                !n.starts_with('0')
                    && n.parse::<u32>().is_ok_and(|v| v >= 2)
                    && n.bytes().all(|c| c.is_ascii_digit())
            })
}
/// Inspect bounded ZIP metadata only; does not decompress, extract,
/// validate payload CRC, trust the manifest, verify APK signature,
/// certify extraction safety, or execute code.
/// Reject ambiguous ZIP64/spanned metadata rather than interpreting incorrectly.
pub fn inspect(path: &Path, limits: InspectionLimits) -> Result<ArchiveInfo> {
    let mut f = File::open(path)?;
    parse_archive(&mut f, limits).map(|(info, _)| info)
}
#[cfg_attr(not(feature = "import-apk"), allow(dead_code))]
#[derive(Debug)]
pub(crate) struct ArchiveEntry {
    pub(crate) name: String,
    pub(crate) method: u16,
    pub(crate) offset: u64,
    pub(crate) packed: u64,
    pub(crate) plain: u64,
    pub(crate) crc: u32,
}
#[cfg(not(feature = "import-apk"))]
#[allow(dead_code)]
const _ENTRY_SCHEMA: usize = std::mem::size_of::<ArchiveEntry>();
pub(crate) fn parse_archive(
    f: &mut File,
    limits: InspectionLimits,
) -> Result<(ArchiveInfo, Vec<ArchiveEntry>)> {
    let (info, entries, _) = parse_index(f, limits, IndexMode::Strict)?;
    Ok((info, entries))
}

/// Narrow alternate index for privately numbered resources, never direct
/// extraction of case-distinct paths. Ordinary archives retain strict policy.
#[cfg(feature = "import-apk")]
pub(crate) fn parse_virtual_native_archive(
    f: &mut File,
    limits: InspectionLimits,
) -> Result<(ArchiveInfo, Vec<ArchiveEntry>, usize)> {
    match parse_index(f, limits, IndexMode::Strict) {
        Ok(result) => Ok(result),
        Err(_) => parse_index(f, limits, IndexMode::VirtualNative),
    }
}

/// A read-only projection of a checked archive index. Only the canonical
/// manifest, resource table, root DEX metadata and ARM64 library entries leave this function.
/// Checked case-distinct assets/ and flat res/ names may be cataloged but their paths are
/// never returned for host extraction. Staging still uses parse_archive,
/// whose strict collision policy and all other structural checks are intact.
#[cfg(feature = "import-apk")]
pub(crate) struct ReadOnlyIndex {
    pub(crate) info: ArchiveInfo,
    pub(crate) entries: Vec<ArchiveEntry>,
    pub(crate) additional_resource_spellings: usize,
}
#[cfg(feature = "import-apk")]
pub(crate) fn read_only_index(f: &mut File, limits: InspectionLimits) -> Result<ReadOnlyIndex> {
    let (info, mut entries, additional_resource_spellings) =
        match parse_index(f, limits, IndexMode::Diagnostic) {
            Ok(result) => result,
            Err(original) => match parse_virtual_native_archive(f, limits) {
                Ok(result) if result.0.kind == ArchiveKind::Apk && result.2 > 0 => result,
                _ => return Err(original),
            },
        };
    entries.retain(|e| {
        matches!(e.name.as_str(), "AndroidManifest.xml" | "resources.arsc")
            || is_dex_file_name(&e.name)
            || e.name.strip_prefix("lib/arm64-v8a/").is_some_and(|name| {
                !name.is_empty() && !name.contains('/') && name.ends_with(".so")
            })
    });
    Ok(ReadOnlyIndex {
        info,
        entries,
        additional_resource_spellings,
    })
}
/// The managed interpreter consumes the retained APK only as in-memory
/// bytes. Its import transaction copies base.apk, never materializes these
/// member paths. Allow the same narrowly validated exact-case res/ names as
/// the read-only inspector, but preserve all structural checks and budgets.
#[cfg(feature = "import-apk")]
fn canonical_managed_library(name: &str) -> bool {
    name.strip_prefix("lib/arm64-v8a/lib")
        .and_then(|name| name.strip_suffix(".so"))
        .and_then(crate::managed_apk::managed_library_member)
        .as_deref()
        == Some(name)
}

/// Discover between one and eight exact canonical direct ARM64 library
/// members from the already validated central index. Other ABIs are ignored;
/// anomalous casing, noncanonical ARM64 members, case-insensitive duplicates,
/// and count overflow all fail closed.
#[cfg(feature = "import-apk")]
pub(crate) fn discover_managed_libraries(entries: &[ArchiveEntry]) -> Result<Vec<String>> {
    const ARM64_PREFIX: &str = "lib/arm64-v8a/";
    use crate::managed_apk::OWNED_STATIC_JINT_MAX_LIBRARIES;
    let mut found: Vec<String> = Vec::new();
    for entry in entries {
        let name = entry.name.as_str();
        let bytes = name.as_bytes();
        if !bytes
            .get(..ARM64_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(ARM64_PREFIX.as_bytes()))
        {
            continue;
        }
        if !name.starts_with(ARM64_PREFIX) {
            return Err(unsupported(
                "managed APK ARM64 library path has anomalous casing",
            ));
        }
        if !canonical_managed_library(name) {
            return Err(unsupported(
                "managed APK has a noncanonical ARM64 library member",
            ));
        }
        if found
            .iter()
            .any(|selected| selected.as_str().eq_ignore_ascii_case(name))
        {
            return Err(unsupported(
                "managed APK has duplicate ARM64 library candidates",
            ));
        }
        if found.len() == OWNED_STATIC_JINT_MAX_LIBRARIES {
            return Err(unsupported(
                "managed APK has more than eight ARM64 library candidates",
            ));
        }
        found.push(name.to_owned());
    }
    if found.is_empty() {
        return Err(unsupported(
            "managed APK has no canonical ARM64 library candidate",
        ));
    }
    Ok(found)
}

#[cfg(feature = "import-apk")]
fn retain_managed_entries(
    entries: &mut Vec<ArchiveEntry>,
    selected_library: impl Fn(&str) -> bool,
) {
    entries.retain(|entry| {
        matches!(
            entry.name.as_str(),
            "AndroidManifest.xml" | "resources.arsc"
        ) || ascii_case_insensitive_ends_with(entry.name.as_str(), ".dex")
            || entry.name.starts_with("res/")
            || selected_library(entry.name.as_str())
    });
}

#[cfg(feature = "import-apk")]
fn managed_read_only_index_selected(
    f: &mut File,
    limits: InspectionLimits,
    selected_library: Option<&str>,
) -> Result<(ArchiveInfo, Vec<ArchiveEntry>)> {
    let (info, mut entries, _) = parse_index(f, limits, IndexMode::Diagnostic)?;
    retain_managed_entries(&mut entries, |name| {
        selected_library.is_some_and(|library| name == library)
    });
    Ok((info, entries))
}

/// Allocation-free ASCII-case-insensitive suffix test for archive member names.
/// Non-ASCII bytes are compared exactly. For a lowercase ASCII suffix such
/// as `.dex`, this matches folding the whole name then calling `ends_with`.
#[cfg(feature = "import-apk")]
pub(crate) fn ascii_case_insensitive_ends_with(name: &str, suffix: &str) -> bool {
    let name = name.as_bytes();
    let suffix = suffix.as_bytes();
    name.len() >= suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

/// Default managed admission: native library entries remain entirely inert.
#[cfg(feature = "import-apk")]
pub(crate) fn managed_read_only_index(
    f: &mut File,
    limits: InspectionLimits,
) -> Result<(ArchiveInfo, Vec<ArchiveEntry>)> {
    managed_read_only_index_selected(f, limits, None)
}

/// Opt-in managed admission retaining exactly one already-validated ARM64
/// library member. No case folding, host lookup, or extra archive pass.
#[cfg(feature = "import-apk")]
pub(crate) fn managed_read_only_index_with_library(
    f: &mut File,
    limits: InspectionLimits,
    selected_library: &str,
) -> Result<(ArchiveInfo, Vec<ArchiveEntry>)> {
    if !canonical_managed_library(selected_library) {
        return Err(malformed("invalid selected ARM64 library member"));
    }
    managed_read_only_index_selected(f, limits, Some(selected_library))
}

/// Opt-in auto discovery from one validated central index. Only between one
/// and eight exact canonical ARM64 members are retained, and extraction still
/// uses the caller's already-open file handle. Combined selected-size limits
/// remain downstream.
#[cfg(feature = "import-apk")]
pub(crate) fn managed_read_only_index_auto_libraries(
    f: &mut File,
    limits: InspectionLimits,
) -> Result<(ArchiveInfo, Vec<ArchiveEntry>, Vec<String>)> {
    let (info, mut entries, _) = parse_index(f, limits, IndexMode::Diagnostic)?;
    let selected = discover_managed_libraries(&entries)?;
    retain_managed_entries(&mut entries, |name| {
        selected.iter().any(|library| library.as_str() == name)
    });
    Ok((info, entries, selected))
}
#[derive(Clone, Copy, Eq, PartialEq)]
enum IndexMode {
    Strict,
    Diagnostic,
    #[cfg_attr(not(feature = "import-apk"), allow(dead_code))]
    VirtualNative,
}
fn flat_ascii_res(name: &str) -> bool {
    name.is_ascii()
        && name
            .strip_prefix("res/")
            .is_some_and(|r| !r.is_empty() && !r.contains('/'))
}
fn portable_virtual_rest(rest: &str) -> bool {
    relative_path_safe(rest)
        && !rest.contains('\\')
        && rest.split('/').all(|part| part.len() <= 255)
}
fn virtual_alias_eligible(name: &str, directory: bool) -> bool {
    !directory
        && name.is_ascii()
        && (flat_ascii_res(name)
            || name
                .strip_prefix("assets/")
                .is_some_and(portable_virtual_rest))
}
fn virtual_namespace_name_ok(name: &str, directory: bool) -> bool {
    if crate::reserved_asset_index_path(name) {
        return false;
    }
    let first = name.split('/').next().unwrap_or(name);
    for root in ["assets", "res"] {
        if first.eq_ignore_ascii_case(root) {
            if first != root {
                return false;
            }
            return if name == root {
                directory
            } else {
                name.strip_prefix(root)
                    .and_then(|r| r.strip_prefix('/'))
                    .is_some_and(portable_virtual_rest)
            };
        }
    }
    true
}

fn parse_index(
    f: &mut File,
    limits: InspectionLimits,
    mode: IndexMode,
) -> Result<(ArchiveInfo, Vec<ArchiveEntry>, usize)> {
    let file_len = f.seek(SeekFrom::End(0))?;
    let tail_len = file_len.min(65_557) as usize;
    if tail_len < 22 {
        return Err(malformed("archive too short"));
    }
    f.seek(SeekFrom::End(-(tail_len as i64)))?;
    let mut tail = vec![0; tail_len];
    f.read_exact(&mut tail)?;
    let mut end = None;
    for i in (0..=tail_len - 22).rev() {
        if tail.get(i..i + 4) == Some(b"PK\x05\x06")
            && (read16(&tail, i + 20)? as usize).checked_add(i + 22) == Some(tail_len)
        {
            end = Some(i);
            break;
        }
    }
    let end = end.ok_or_else(|| malformed("ZIP end record missing"))?;
    let entries_disk = read16(&tail, end + 8)?;
    let total = read16(&tail, end + 10)?;
    if read16(&tail, end + 4)? != 0 || read16(&tail, end + 6)? != 0 || entries_disk != total {
        return Err(unsupported("split-disk ZIP not supported"));
    }
    let raw_sz = read32(&tail, end + 12)?;
    let raw_off = read32(&tail, end + 16)?;
    if raw_sz == u32::MAX || raw_off == u32::MAX || total == u16::MAX {
        return Err(unsupported("ZIP64 not yet supported"));
    }
    let sz = raw_sz as usize;
    let off = raw_off as u64;
    let entries = total as usize;
    if sz > limits.max_central_bytes
        || entries > limits.max_entries
        || off
            .checked_add(sz as u64)
            .is_none_or(|v| v > file_len - tail_len as u64 + end as u64)
    {
        return Err(malformed("invalid or oversized central directory"));
    }
    f.seek(SeekFrom::Start(off))?;
    let mut data = vec![0; sz];
    f.read_exact(&mut data)?;
    let mut cursor = 0usize;
    let mut seen: HashMap<String, Option<usize>> = HashMap::new();
    let mut additional_spellings = HashSet::new();
    let mut directory_spellings = crate::virtual_asset_index::DirectorySpellings::default();
    let mut local_ranges = Vec::with_capacity(entries);
    let mut files = Vec::with_capacity(entries);
    let mut abis = BTreeSet::new();
    let (mut has_manifest, mut has_dex) = (false, false);
    let mut nested_apks = Vec::new();
    let mut unpacked = 0u64;
    for _ in 0..entries {
        let h = data
            .get(
                cursor
                    ..cursor
                        .checked_add(46)
                        .ok_or_else(|| malformed("entry overflow"))?,
            )
            .ok_or_else(|| malformed("truncated central entry"))?;
        if &h[..4] != b"PK\x01\x02" {
            return Err(malformed("invalid central entry signature"));
        }
        let flags = read16(h, 8)?;
        if flags & 1 != 0 {
            return Err(unsupported("encrypted ZIP entry"));
        }
        let packed = read32(h, 20)?;
        let plain = read32(h, 24)?;
        let local = read32(h, 42)?;
        if packed == u32::MAX || plain == u32::MAX || local == u32::MAX {
            return Err(unsupported("ZIP64 entry"));
        }
        if read16(h, 34)? != 0 || u64::from(local) >= off {
            return Err(malformed("invalid local entry location"));
        }
        let attrs = read32(h, 38)?;
        let creator = h[5];
        if creator == 3 && (attrs >> 16) & 0o170000 == 0o120000 {
            return Err(malformed("ZIP symlink rejected"));
        }
        let n = read16(h, 28)? as usize;
        let e = read16(h, 30)? as usize;
        let c = read16(h, 32)? as usize;
        let name_start = cursor + 46;
        cursor = name_start
            .checked_add(n)
            .and_then(|v| v.checked_add(e))
            .and_then(|v| v.checked_add(c))
            .ok_or_else(|| malformed("entry size overflow"))?;
        if cursor > data.len() {
            return Err(malformed("truncated name, extra or comment"));
        }
        let raw = std::str::from_utf8(&data[name_start..name_start + n])
            .map_err(|_| unsupported("non-UTF-8 ZIP name"))?;
        let is_directory = raw.ends_with('/');
        let name = raw.strip_suffix('/').unwrap_or(raw);
        if raw.contains('\\')
            || name.len() > 4096
            || name.split('/').count() > 256
            || !relative_path_safe(name)
        {
            return Err(malformed("unsafe or ambiguous archive path"));
        }
        if mode == IndexMode::VirtualNative && !virtual_namespace_name_ok(name, is_directory) {
            return Err(malformed("unsafe or ambiguous archive path"));
        }
        if mode != IndexMode::Diagnostic && !directory_spellings.register(name, is_directory) {
            return Err(malformed("unsafe or ambiguous archive directory spelling"));
        }
        let lower = name.to_lowercase();
        // Never publish case-distinct resource names as host filesystem paths.
        if let Some(first) = seen.get(&lower) {
            let original: Option<&ArchiveEntry> = first.and_then(|i| files.get(i));
            let allowed = match mode {
                IndexMode::Strict => false,
                IndexMode::Diagnostic => {
                    !is_directory
                        && flat_ascii_res(name)
                        && original
                            .is_some_and(|entry| flat_ascii_res(&entry.name) && entry.name != name)
                }
                IndexMode::VirtualNative => {
                    virtual_alias_eligible(name, is_directory)
                        && original.is_some_and(|entry| {
                            virtual_alias_eligible(&entry.name, false) && entry.name != name
                        })
                }
            };
            if !allowed || !additional_spellings.insert(name.to_owned()) {
                return Err(malformed("unsafe or ambiguous archive path"));
            }
        } else {
            seen.insert(lower, (!is_directory).then_some(files.len()));
        }
        let local = u64::from(local);
        if local.checked_add(30).is_none_or(|v| v > off) {
            return Err(malformed("truncated local entry"));
        }
        f.seek(SeekFrom::Start(local))?;
        let mut lh = [0u8; 30];
        f.read_exact(&mut lh)?;
        if &lh[..4] != b"PK\x03\x04"
            || read16(&lh, 6)? != flags
            || read16(&lh, 8)? != read16(h, 10)?
            || usize::from(read16(&lh, 26)?) != n
        {
            return Err(malformed("central/local header mismatch"));
        }
        if flags & 8 == 0
            && (read32(&lh, 14)? != read32(h, 16)?
                || read32(&lh, 18)? != packed
                || read32(&lh, 22)? != plain)
        {
            return Err(malformed("central/local size or CRC mismatch"));
        }
        let payload_end = local
            .checked_add(30)
            .and_then(|v| v.checked_add(n as u64))
            .and_then(|v| v.checked_add(u64::from(u16::from_le_bytes([lh[28], lh[29]]))))
            .and_then(|v| v.checked_add(u64::from(packed)))
            .ok_or_else(|| malformed("local entry range overflow"))?;
        if payload_end > off {
            return Err(malformed("local payload overlaps central directory"));
        }
        let mut local_name = vec![0; n];
        f.read_exact(&mut local_name)?;
        if local_name != raw.as_bytes() {
            return Err(malformed("central/local filename mismatch"));
        }
        local_ranges.push((local, payload_end));
        unpacked = unpacked
            .checked_add(u64::from(plain))
            .ok_or_else(|| malformed("unpacked size overflow"))?;
        if unpacked > limits.max_advertised_unpacked_bytes {
            return Err(malformed("archive advertised expansion exceeds limit"));
        }
        if is_directory {
            continue;
        }
        files.push(ArchiveEntry {
            name: name.to_owned(),
            method: read16(h, 10)?,
            offset: payload_end - u64::from(packed),
            packed: u64::from(packed),
            plain: u64::from(plain),
            crc: read32(h, 16)?,
        });
        has_manifest |= name == "AndroidManifest.xml";
        has_dex |= is_dex_file_name(name);
        if name.ends_with(".apk") {
            nested_apks.push(name.to_owned());
        }
        let parts: Vec<_> = name.split('/').collect();
        if parts.len() == 3 && parts[0] == "lib" && parts[2].ends_with(".so") {
            abis.insert(match parts[1] {
                "arm64-v8a" => Abi::Arm64,
                "armeabi-v7a" => Abi::ArmV7,
                "x86_64" => Abi::X86_64,
                "x86" => Abi::X86,
                _ => Abi::Other,
            });
        }
    }
    for name in seen.keys() {
        for (index, _) in name.match_indices('/') {
            if matches!(seen.get(&name[..index]), Some(Some(_))) {
                return Err(malformed("archive file used as directory"));
            }
        }
    }
    local_ranges.sort_unstable();
    if local_ranges.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err(malformed("local ZIP entries overlap"));
    }
    if cursor != data.len() {
        return Err(unsupported(
            "unsupported trailing central-directory metadata",
        ));
    }
    let kind = if has_manifest {
        ArchiveKind::Apk
    } else if !nested_apks.is_empty() {
        ArchiveKind::SplitBundle
    } else {
        ArchiveKind::OtherZip
    };
    Ok((
        ArchiveInfo {
            kind,
            entries,
            abis,
            has_manifest,
            has_dex,
            nested_apks,
            advertised_unpacked_bytes: unpacked,
        },
        files,
        additional_spellings.len(),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    // An original minimal ZIP fixture containing local and central metadata.
    // Contents are intentionally empty; this tests structural inspection only.
    fn zip_fixture(name: &str) -> Vec<u8> {
        let mut z = vec![0; 30];
        z[..4].copy_from_slice(b"PK\x03\x04");
        z[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(name.as_bytes());
        let off = z.len() as u32;
        let mut c = vec![0; 46];
        c[..4].copy_from_slice(b"PK\x01\x02");
        c[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend(c);
        z.extend(name.as_bytes());
        let sz = z.len() as u32 - off;
        let mut e = vec![0; 22];
        e[..4].copy_from_slice(b"PK\x05\x06");
        e[8..10].copy_from_slice(&1u16.to_le_bytes());
        e[10..12].copy_from_slice(&1u16.to_le_bytes());
        e[12..16].copy_from_slice(&sz.to_le_bytes());
        e[16..20].copy_from_slice(&off.to_le_bytes());
        z.extend(e);
        z
    }
    #[test]
    fn inspect_owned_archive() {
        let base =
            std::env::temp_dir().join(format!("armr-owned-fixture-{}.zip", std::process::id()));
        std::fs::write(&base, zip_fixture("lib/arm64-v8a/libfixture.so")).unwrap();
        let report = inspect(&base, InspectionLimits::default()).unwrap();
        assert!(report.abis.contains(&Abi::Arm64));
        assert_eq!(report.entries, 1);
        assert!(!report.has_manifest);
        for (name, manifest, dex) in [
            ("AndroidManifest.xml/", false, false),
            ("AndroidManifest.xml", true, false),
            ("classes2.dex", false, true),
            ("classesXYZ.dex", false, false),
            ("classes02.dex", false, false),
            ("classes.dex/", false, false),
        ] {
            std::fs::write(&base, zip_fixture(name)).unwrap();
            let i = inspect(&base, InspectionLimits::default()).unwrap();
            assert_eq!((i.has_manifest, i.has_dex), (manifest, dex), "{name}");
        }
        let mut mismatched = zip_fixture("safe");
        mismatched[30] = b'x';
        std::fs::write(&base, mismatched).unwrap();
        assert!(inspect(&base, InspectionLimits::default()).is_err());
        std::fs::write(&base, zip_fixture("../escape")).unwrap();
        assert!(inspect(&base, InspectionLimits::default()).is_err());
        std::fs::remove_file(base).unwrap();
    }
}

#[cfg(all(test, feature = "import-apk"))]
mod ascii_suffix_tests {
    use super::ascii_case_insensitive_ends_with;

    fn controlled_names() -> Vec<String> {
        (0..12_000)
            .map(|i| match i % 5 {
                0 => format!("assets/armr_unused_bulk/asset_{i:05}.bin"),
                1 => format!("assets/armr_unused_tiny/entry_{i:05}.txt"),
                2 => format!("res/drawable/icon_{i:05}.png"),
                3 => format!("assets/Dir{}/Member_{i:05}.DEX", i % 7),
                _ => format!("assets/Дир{}/Élément_{i:05}.DeX", i % 11),
            })
            .collect()
    }

    #[test]
    fn suffix_check_matches_to_ascii_lowercase_expression() {
        for name in [
            "classes.dex",
            "classes.DEX",
            "classes.DeX",
            "a/b/classes.dEx",
            "classes.dex.bak",
            ".dex",
            "DEX",
            "x",
            "",
            "é.dex",
            "é.DEX",
            "é.DÉX",
            "classes.déx",
            "classes.dex ",
            "folder.dex/name",
            "𝔻𝕖𝕩.dex",
            "𝔻𝕖𝕩.DEX",
            "𝔻𝕖𝕩.DÉX",
        ] {
            assert_eq!(
                ascii_case_insensitive_ends_with(name, ".dex"),
                name.to_ascii_lowercase().ends_with(".dex"),
                "{name:?}"
            );
        }

        // Controlled 12,000-entry Unicode/asset-heavy archive-name list.
        // The helper and original expression must return the same result.
        let names = controlled_names();
        for name in &names {
            assert_eq!(
                ascii_case_insensitive_ends_with(name, ".dex"),
                name.to_ascii_lowercase().ends_with(".dex"),
                "{name:?}"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "explicit Linux release microbenchmark; run with --ignored --nocapture"]
    fn measure_dex_suffix_paired() {
        const WARMUP_PAIRS: usize = 3;
        const SAMPLES: usize = 31;
        let names = controlled_names();
        assert_eq!(names.len(), 12_000);

        fn time_old(names: &[String]) -> (usize, u128) {
            let start = std::time::Instant::now();
            let count = std::hint::black_box(names)
                .iter()
                .filter(|name| std::hint::black_box(name.to_ascii_lowercase().ends_with(".dex")))
                .count();
            let elapsed_ns = start.elapsed().as_nanos();
            (count, elapsed_ns)
        }

        fn time_new(names: &[String]) -> (usize, u128) {
            let start = std::time::Instant::now();
            let count = std::hint::black_box(names)
                .iter()
                .filter(|name| {
                    std::hint::black_box(ascii_case_insensitive_ends_with(name.as_str(), ".dex"))
                })
                .count();
            let elapsed_ns = start.elapsed().as_nanos();
            (count, elapsed_ns)
        }

        let mut old_samples_ns = Vec::with_capacity(SAMPLES);
        let mut new_samples_ns = Vec::with_capacity(SAMPLES);
        let mut matched = None;
        for iteration in 0..WARMUP_PAIRS + SAMPLES {
            let (old_count, old_ns, new_count, new_ns) = if iteration % 2 == 0 {
                let (old_count, old_ns) = time_old(&names);
                let (new_count, new_ns) = time_new(&names);
                (old_count, old_ns, new_count, new_ns)
            } else {
                let (new_count, new_ns) = time_new(&names);
                let (old_count, old_ns) = time_old(&names);
                (old_count, old_ns, new_count, new_ns)
            };
            assert_eq!(old_count, new_count);
            match matched {
                Some(expected) => assert_eq!(old_count, expected),
                None => matched = Some(old_count),
            }
            if iteration >= WARMUP_PAIRS {
                old_samples_ns.push(old_ns);
                new_samples_ns.push(new_ns);
            }
        }
        let matched = matched.expect("at least one measured pair");
        assert_eq!(old_samples_ns.len(), SAMPLES);
        assert_eq!(new_samples_ns.len(), SAMPLES);

        let median_ns = |samples: &[u128]| {
            let mut ordered = samples.to_vec();
            ordered.sort_unstable();
            ordered[ordered.len() / 2]
        };

        println!(
            "ARMR_DEX_SUFFIX_PAIRED names={} warmup_pairs={} samples={}",
            names.len(),
            WARMUP_PAIRS,
            SAMPLES
        );
        println!(
            "ARMR_DEX_SUFFIX path=old count={} median_ns={} samples_ns={:?}",
            matched,
            median_ns(&old_samples_ns),
            old_samples_ns
        );
        println!(
            "ARMR_DEX_SUFFIX path=new count={} median_ns={} samples_ns={:?}",
            matched,
            median_ns(&new_samples_ns),
            new_samples_ns
        );
    }
}
