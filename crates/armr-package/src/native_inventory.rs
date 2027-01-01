//! Bounded read-only inventory. No guest execution, staging, symbol resolution,
//! remote lookup, file named by DT_NEEDED, or claim about a driver/provider.
use crate::archive::{read_only_index, ReadOnlyIndex};
use crate::stage::extract;
use crate::{ArchiveKind, InspectionLimits};
use armr_types::Result;
use std::{collections::BTreeSet, path::Path};

pub const NATIVE_INVENTORY_MEMBER_MIB: u64 = 64;
pub const NATIVE_INVENTORY_TOTAL_MIB: u64 = 128;
const MEMBER: u64 = NATIVE_INVENTORY_MEMBER_MIB * 1024 * 1024;
const TOTAL: u64 = NATIVE_INVENTORY_TOTAL_MIB * 1024 * 1024;
const MODULES: usize = 24;
const LABELS: usize = 64;

pub struct NativeMetadata {
    pub needed_in_apk: Vec<String>,
    pub needed_external: Vec<String>,
    pub needed_count: usize,
    pub strong_imports: usize,
    pub import_labels: Vec<(String, bool, Option<String>)>,
    pub weak_imports: usize,
    pub unsupported_relocations: Vec<u32>,
    pub static_tls: bool,
}
pub struct NativeInventoryItem {
    pub name: String,
    pub metadata: std::result::Result<NativeMetadata, String>,
}
pub struct NativeInventory {
    pub kind: ArchiveKind,
    pub entries: usize,
    pub size_bytes: usize,
    pub dex_present: bool,
    pub dex_root_member_count: usize,
    pub dex_root_plain_bytes: u64,
    pub dex_root_packed_bytes: u64,
    pub additional_case_resource_names: usize,
    pub dex_only_candidate: bool,
    pub native_count: usize,
    pub modules: Vec<NativeInventoryItem>,
}
fn soname(path: &str) -> Option<&str> {
    path.strip_prefix("lib/arm64-v8a/")
        .filter(|v| !v.is_empty() && !v.contains('/') && v.ends_with(".so"))
}
// Preserve lexical order in reports. Never print an unbounded guest string;
// the CLI debug-escapes all of these labels, including control characters.
fn label(raw: &[u8]) -> String {
    const N: usize = 192;
    let mut v = String::from_utf8_lossy(&raw[..raw.len().min(N)]).into_owned();
    if raw.len() > N {
        v.push('…');
    }
    v
}
pub fn inspect_native_inventory(path: &Path, list_imports: bool) -> Result<NativeInventory> {
    let (mut file, size_bytes) = armr_platform::host_files::open_regular(path, u64::MAX)?;
    let ReadOnlyIndex {
        info: archive,
        entries,
        additional_resource_spellings,
    } = read_only_index(&mut file, InspectionLimits::default())?;
    let mut out = NativeInventory {
        kind: archive.kind,
        entries: archive.entries,
        size_bytes,
        dex_present: archive.has_dex,
        dex_root_member_count: 0,
        dex_root_plain_bytes: 0,
        dex_root_packed_bytes: 0,
        additional_case_resource_names: additional_resource_spellings,
        dex_only_candidate: archive.kind == ArchiveKind::Apk
            && archive.has_dex
            && archive.abis.is_empty(),
        native_count: 0,
        modules: vec![],
    };
    if archive.kind != ArchiveKind::Apk {
        return Ok(out);
    }
    for e in &entries {
        if crate::archive::is_dex_file_name(&e.name) {
            out.dex_root_member_count += 1;
            out.dex_root_plain_bytes = out.dex_root_plain_bytes.saturating_add(e.plain);
            out.dex_root_packed_bytes = out.dex_root_packed_bytes.saturating_add(e.packed);
        }
    }

    let mut selected = entries
        .iter()
        .filter_map(|e| Some((soname(&e.name)?, e)))
        .collect::<Vec<_>>();
    selected.sort_by_key(|(name, _)| *name);
    let supplied: BTreeSet<&[u8]> = selected.iter().map(|(name, _)| name.as_bytes()).collect();
    out.native_count = selected.len();
    let mut remaining = TOTAL;
    for (name, e) in selected.into_iter().take(MODULES) {
        let inspected = (|| -> std::result::Result<NativeMetadata, String> {
            if e.plain > MEMBER || e.packed > MEMBER || e.plain > remaining {
                return Err("member exceeds static-inspection budget".into());
            }
            remaining -= e.plain;
            let mut data = Vec::with_capacity(e.plain as usize);
            extract(&mut file, e, &mut data)
                .map_err(|err| format!("entry verification: {:?}", err.kind))?;
            let p = armr_elf::LoadPlan::parse(&data, 0x4000_0000)
                .map_err(|err| format!("ELF load plan: {err:?}"))?;
            let d = p
                .dynamic()
                .map_err(|err| format!("ELF dynamic metadata: {err:?}"))?;
            let r = d
                .inspect_relocations()
                .map_err(|err| format!("ELF relocations: {err:?}"))?;
            let mut m = NativeMetadata {
                needed_in_apk: vec![],
                needed_external: vec![],
                needed_count: d.needed().len(),
                import_labels: if list_imports {
                    r.imports
                        .iter()
                        .take(256)
                        .map(|i| (label(i.symbol), i.weak, i.version.map(|v| label(v.version))))
                        .collect()
                } else {
                    Vec::new()
                },
                strong_imports: r.imports.iter().filter(|i| !i.weak).count(),
                weak_imports: r.imports.iter().filter(|i| i.weak).count(),
                unsupported_relocations: r.unsupported.keys().copied().take(LABELS).collect(),
                static_tls: r.static_tls_required,
            };
            for &needed in d.needed().iter().take(LABELS) {
                if supplied.contains(needed) {
                    m.needed_in_apk.push(label(needed));
                } else {
                    m.needed_external.push(label(needed));
                }
            }
            Ok(m)
        })();
        out.modules.push(NativeInventoryItem {
            name: label(name.as_bytes()),
            metadata: inspected,
        });
    }
    Ok(out)
}
