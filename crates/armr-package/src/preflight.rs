//! Bounded offline APK execution-prerequisite inspection. ZIP/DEX checks are
//! format checks, not authentication, code verification, or a managed runtime.
use crate::{
    archive::{is_dex_file_name, parse_archive, ArchiveEntry},
    native_activity::{root_dex_candidate, MANIFEST_CAP},
    stage::extract,
    Abi, ArchiveInfo, ArchiveKind, InspectionLimits, NativeActivityRoute,
};
use armr_types::{ErrorKind, Result};
use std::{collections::BTreeMap, fs::File, path::Path};

const DEX_ENTRY_CAP: u64 = 16 * 1024 * 1024;
const DEX_TOTAL_CAP: u64 = 32 * 1024 * 1024;
const DEX_COUNT_CAP: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApkCodeKind {
    DexOnly,
    Arm64WithDex,
    ForeignWithDex,
    Arm64Native,
    ForeignNative,
    Unknown,
}
impl ApkCodeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::DexOnly => "dex_only",
            Self::Arm64WithDex => "mixed_arm64_dex",
            Self::ForeignWithDex => "dex_foreign_native",
            Self::Arm64Native => "native_arm64_candidate",
            Self::ForeignNative => "foreign_native",
            Self::Unknown => "unknown",
        }
    }
    pub fn prerequisite(self) -> &'static str {
        match self {
            Self::DexOnly => "bounded_managed_route_unchecked",
            Self::ForeignWithDex => "foreign_native_and_general_managed_backend_unavailable",
            Self::Arm64WithDex => "native_profile_possible_general_art_unavailable",
            Self::Arm64Native => "native_profile_required",
            Self::ForeignNative => "supported_arm64_payload_required",
            Self::Unknown => "unknown_not_executed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataCheck {
    Absent,
    Checked,
    Malformed,
    Unknown,
}
impl MetadataCheck {
    pub fn label(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Checked => "checked",
            Self::Malformed => "malformed",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug)]
pub struct ApkPreflight {
    pub archive: ArchiveInfo,
    pub code: ApkCodeKind,
    pub manifest_metadata: MetadataCheck,
    pub manifest_has_code: Option<bool>,
    /// Literal native-only route candidate, not an executable compatibility claim.
    pub native_activity: Option<NativeActivityRoute>,
    pub native_activity_refusal: Option<String>,
    /// Bounded ZIP length/CRC and DEX header, table ranges, map and Adler32.
    /// Not bytecode, class verifier, APK signature or Android compatibility.
    pub dex_header: MetadataCheck,
    pub dex_entries: usize,
    pub dex_checked: usize,
    pub notes: Vec<String>,
}
impl ApkPreflight {
    pub fn native_activity_for_profile(
        &self,
        package: &str,
        root: &str,
    ) -> Result<&NativeActivityRoute> {
        let route = self.native_activity.as_ref().ok_or_else(|| {
            armr_types::ArmrError::new(
                ErrorKind::Unsupported,
                self.native_activity_refusal
                    .as_deref()
                    .unwrap_or("NativeActivity prerequisites not established"),
            )
        })?;
        route.match_profile(package, root)?;
        Ok(route)
    }
    /// Only a missing-native, managed-only candidate is an early refusal.
    /// The importer checks its exact required root library first, and never
    /// rejects a supported native+DEX profile based solely on managed bytes.
    pub fn managed_import_refusal(&self) -> Option<String> {
        if !matches!(
            self.code,
            ApkCodeKind::DexOnly | ApkCodeKind::ForeignWithDex
        ) {
            return None;
        }
        let prefix = if self.manifest_metadata == MetadataCheck::Malformed
            || self.dex_header == MetadataCheck::Malformed
        {
            "Package has malformed Android manifest or DEX metadata."
        } else {
            "Package contains managed Android DEX code but no ARM64 native libraries."
        };
        Some(format!(
            "{prefix} ARMR cannot launch a general DEX/Android Activity yet; a real Android execution backend is required (manifest={}, DEX header={}). Choose the native ARM64 build for a supported native profile if one exists.",
            self.manifest_metadata.label(), self.dex_header.label()
        ))
    }
}

fn code_kind(archive: &ArchiveInfo) -> ApkCodeKind {
    if archive.kind != ArchiveKind::Apk {
        return ApkCodeKind::Unknown;
    }
    match (
        archive.has_dex,
        archive.abis.contains(&Abi::Arm64),
        archive.abis.is_empty(),
    ) {
        (true, true, _) => ApkCodeKind::Arm64WithDex,
        (true, false, true) => ApkCodeKind::DexOnly,
        (true, false, false) => ApkCodeKind::ForeignWithDex,
        (false, true, _) => ApkCodeKind::Arm64Native,
        (false, false, false) => ApkCodeKind::ForeignNative,
        _ => ApkCodeKind::Unknown,
    }
}

fn read_entry(
    file: &mut File,
    entry: &ArchiveEntry,
    cap: u64,
) -> std::result::Result<Vec<u8>, MetadataCheck> {
    if entry.plain > cap || entry.packed > cap {
        return Err(MetadataCheck::Unknown);
    }
    let mut bytes = Vec::with_capacity(entry.plain as usize);
    extract(file, entry, &mut bytes).map_err(|error| {
        if matches!(error.kind, ErrorKind::InvalidInput | ErrorKind::Overflow) {
            MetadataCheck::Malformed
        } else {
            MetadataCheck::Unknown
        }
    })?;
    Ok(bytes)
}

/// Parse the standard single-file DEX header formats and map envelope.
/// Unrecognized container/byte order is explicitly unknown rather than valid.
/// No instructions are dispatched and no classes are loaded.
pub(crate) fn dex_header(bytes: &[u8]) -> std::result::Result<(), (MetadataCheck, &'static str)> {
    use MetadataCheck::{Malformed, Unknown};
    let bad = |msg| (Malformed, msg);
    if bytes.len() < 8 {
        return Err(bad("truncated DEX magic"));
    }
    if &bytes[..4] != b"dex\n" || bytes[7] != 0 {
        return Err(if &bytes[..4] == b"cdex" {
            (Unknown, "compact DEX is not inspected")
        } else {
            bad("invalid DEX magic")
        });
    }
    if !matches!(&bytes[4..7], b"035" | b"037" | b"038" | b"039" | b"040") {
        return Err((Unknown, "unrecognized or container DEX version"));
    }
    if bytes.len() < 112 {
        return Err(bad("truncated DEX header"));
    }
    let word = |offset: usize| -> Option<usize> {
        Some(
            u32::from_le_bytes(bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?)
                as usize,
        )
    };
    let get = |offset| word(offset).ok_or_else(|| bad("truncated DEX field"));
    if get(40)? == 0x7856_3412 {
        return Err((Unknown, "reverse-endian DEX is not inspected"));
    }
    if get(40)? != 0x1234_5678 || get(36)? != 112 || get(32)? != bytes.len() {
        return Err(bad("invalid DEX endian, header or file length"));
    }
    if adler2::adler32_slice(&bytes[12..]) as usize != get(8)? {
        return Err(bad("DEX content checksum mismatch"));
    }
    let data_off = get(108)?;
    let data_len = get(104)?;
    if data_off < 112
        || data_off % 4 != 0
        || data_len == 0
        || data_len % 4 != 0
        || data_off.checked_add(data_len) != Some(bytes.len())
    {
        return Err(bad("invalid DEX data range"));
    }
    // Link data is runtime-specific, so do not guess its semantics.
    if get(44)? != 0 || get(48)? != 0 {
        return Err((Unknown, "runtime-specific DEX link data not inspected"));
    }

    let mut fixed = BTreeMap::from([(0u16, (1usize, 0usize))]);
    let mut ranges = vec![(0, 112)];
    for (kind, count_field, offset_field, width) in [
        (1u16, 56, 60, 4),
        (2, 64, 68, 4),
        (3, 72, 76, 12),
        (4, 80, 84, 8),
        (5, 88, 92, 8),
        (6, 96, 100, 32),
    ] {
        let count = get(count_field)?;
        let offset = get(offset_field)?;
        if count == 0 {
            if offset != 0 {
                return Err(bad("empty DEX table has nonzero offset"));
            }
            continue;
        }
        let end = count
            .checked_mul(width)
            .and_then(|n| offset.checked_add(n))
            .ok_or_else(|| bad("DEX table range overflow"))?;
        if offset < 112 || offset % 4 != 0 || end > data_off {
            return Err(bad("invalid DEX fixed table range"));
        }
        ranges.push((offset, end));
        fixed.insert(kind, (count, offset));
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err(bad("overlapping DEX fixed tables"));
    }
    let map_off = get(52)?;
    if map_off < data_off || map_off % 4 != 0 {
        return Err(bad("invalid DEX map offset"));
    }
    let map_count = get(map_off)?;
    if map_count == 0
        || map_count > 256
        || map_off
            .checked_add(4)
            .and_then(|at| at.checked_add(map_count * 12))
            .is_none_or(|end| end > bytes.len())
    {
        return Err(bad("invalid DEX map length"));
    }
    fixed.insert(0x1000, (1, map_off));
    let mut seen = BTreeMap::new();
    let mut last = None;
    for i in 0..map_count {
        let at = map_off + 4 + i * 12;
        let kind = u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
        if bytes[at + 2..at + 4] != [0, 0] {
            return Err(bad("invalid DEX map reserved field"));
        }
        let count = get(at + 4)?;
        let offset = get(at + 8)?;
        if count == 0
            || offset >= bytes.len()
            || last.is_some_and(|n| n >= offset)
            || seen.insert(kind, (count, offset)).is_some()
        {
            return Err(bad("invalid or ambiguous DEX map item"));
        }
        last = Some(offset);
    }
    for (kind, expected) in fixed {
        if seen.get(&kind) != Some(&expected) {
            return Err(bad("DEX map and header disagree"));
        }
    }
    Ok(())
}

/// Read-only bounded preflight. The manifest uses the existing binary XML
/// reader and exact ZIP extraction; DEX payloads are inspected only within
/// the explicit per-file and aggregate caps. A split bundle is not recursively
/// unpacked or treated as a plain APK.
pub fn inspect_apk_preflight(source: &Path, limits: InspectionLimits) -> Result<ApkPreflight> {
    inspect_apk_preflight_inner(source, limits, false)
}
/// Native-only checked alternate route. It does not grant ordinary staging
/// permission for case-distinct paths or change any DEX/manifest gate.
pub fn inspect_native_virtual_preflight(
    source: &Path,
    limits: InspectionLimits,
) -> Result<ApkPreflight> {
    inspect_apk_preflight_inner(source, limits, true)
}
fn inspect_apk_preflight_inner(
    source: &Path,
    limits: InspectionLimits,
    virtual_assets: bool,
) -> Result<ApkPreflight> {
    if !std::fs::metadata(source)?.is_file() {
        return Err(armr_types::ArmrError::new(
            ErrorKind::InvalidInput,
            "expected regular APK file",
        ));
    }
    let (mut file, _) = armr_platform::host_files::open_regular(source, u64::MAX)?;
    let (archive, entries) = if virtual_assets {
        let (archive, entries, _) =
            crate::archive::parse_virtual_native_archive(&mut file, limits)?;
        (archive, entries)
    } else {
        parse_archive(&mut file, limits)?
    };
    let code = code_kind(&archive);
    let mut report = ApkPreflight {
        archive,
        code,
        manifest_metadata: MetadataCheck::Absent,
        manifest_has_code: None,
        native_activity: None,
        native_activity_refusal: Some(
            "NativeActivity requires one monolithic native APK and checked manifest".into(),
        ),
        dex_header: MetadataCheck::Absent,
        dex_entries: 0,
        dex_checked: 0,
        notes: Vec::new(),
    };
    if report.archive.kind != ArchiveKind::Apk {
        report.notes.push(
            "No root Android manifest; nested/split APKs are not inspected by this preflight."
                .into(),
        );
        if report.archive.has_dex {
            report.dex_header = MetadataCheck::Unknown;
        }
        return Ok(report);
    }
    if let Some(entry) = entries.iter().find(|e| e.name == "AndroidManifest.xml") {
        match read_entry(&mut file, entry, MANIFEST_CAP) {
            Ok(bytes) => match crate::parse_binary_manifest(&bytes) {
                Ok(mut m) => {
                    report.manifest_metadata = MetadataCheck::Checked;
                    report.manifest_has_code = Some(m.has_code);
                    if m.optional_shared_libraries != 0 {
                        report.notes.push(format!(
                            "{} explicitly optional shared-library declaration(s); absence alone does not block native launch. No library or service is provided by this declaration.",
                            m.optional_shared_libraries
                        ));
                    }
                    if m.has_resource_metadata() {
                        report.notes.push("Manifest contains typed metadata resource references; manifest-apk separately reads the bounded base resource table for invariant values.".into());
                    }
                    if entries.iter().any(|e| root_dex_candidate(&e.name)) {
                        report.native_activity_refusal = Some("NativeActivity route refuses root DEX; managed Android runtime required".into());
                    } else if !report.archive.nested_apks.is_empty() {
                        report.native_activity_refusal =
                            Some("NativeActivity route does not admit nested/split APKs".into());
                    } else {
                        if m.has_native_route_resources() {
                            if let Some(table) = entries.iter().find(|e| e.name == "resources.arsc")
                            {
                                if let Ok(bytes) =
                                    read_entry(&mut file, table, crate::MAX_RESOURCE_TABLE as u64)
                                {
                                    if let Ok(resources) =
                                        crate::parse_package_resources(&bytes, &m.package)
                                    {
                                        m.resolve_resource_metadata(&resources);
                                    }
                                }
                            }
                        }
                        match m.native_activity_route() {
                            Ok(route) if entries.iter().any(|e| e.name == route.root_library) => {
                                report.native_activity = Some(route);
                                report.native_activity_refusal = None;
                            }
                            Ok(_) => {
                                report.native_activity_refusal = Some(
                                    "NativeActivity manifest's exact ARM64 library is missing"
                                        .into(),
                                )
                            }
                            Err(e) => report.native_activity_refusal = Some(e.message),
                        }
                    }
                }
                Err(e) => {
                    report.manifest_metadata = if e.kind == ErrorKind::InvalidInput {
                        MetadataCheck::Malformed
                    } else {
                        MetadataCheck::Unknown
                    };
                    report.native_activity_refusal = Some(format!(
                        "NativeActivity manifest unresolved or malformed: {}",
                        e.message
                    ));
                    report
                        .notes
                        .push(format!("Manifest metadata: {}", e.message));
                }
            },
            Err(state) => {
                report.manifest_metadata = state;
                report.notes.push(
                    "Manifest exceeds the inspection bound or could not be read/CRC checked."
                        .into(),
                );
            }
        }
    }
    let dex: Vec<_> = entries
        .iter()
        .filter(|e| is_dex_file_name(&e.name))
        .collect();
    report.dex_entries = dex.len();
    if dex.is_empty() {
        return Ok(report);
    }
    report.dex_header = MetadataCheck::Checked;
    let mut remaining = DEX_TOTAL_CAP;
    if dex.len() > DEX_COUNT_CAP {
        report.dex_header = MetadataCheck::Unknown;
        report
            .notes
            .push("DEX entry count exceeds preflight cap.".into());
    }
    if !dex.iter().any(|e| e.name == "classes.dex") {
        report.dex_header = MetadataCheck::Malformed;
        report
            .notes
            .push("Root primary classes.dex is missing.".into());
    }
    for entry in dex.into_iter().take(DEX_COUNT_CAP) {
        let cost = entry.plain.max(entry.packed);
        let result = if cost > DEX_ENTRY_CAP.min(remaining) {
            Err((MetadataCheck::Unknown, "bounded DEX size budget exceeded"))
        } else {
            remaining -= cost;
            read_entry(&mut file, entry, DEX_ENTRY_CAP)
                .map_err(|state| (state, "DEX entry length/CRC could not be checked"))
                .and_then(|bytes| dex_header(&bytes))
        };
        match result {
            Ok(()) => report.dex_checked += 1,
            Err((state, why)) => {
                if state == MetadataCheck::Malformed
                    || report.dex_header != MetadataCheck::Malformed
                {
                    report.dex_header = state;
                }
                report.notes.push(format!("{}: {why}", entry.name));
            }
        }
    }
    Ok(report)
}
