//! Read-only source-index and selective-link diagnosis of an original APK.
//! No staging, code execution, native library extraction, or package trust.
use crate::{
    archive::{is_dex_file_name, read_only_index, ArchiveEntry},
    dex_metadata::sparse_dex_report,
    native_activity::MANIFEST_CAP,
    stage::extract,
    ArchiveKind, InspectionLimits, DEX_METADATA_FILE_CAP,
};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{fs::File, path::Path};
fn refusal(message: &str) -> ArmrError {
    ArmrError::new(ErrorKind::Unsupported, message)
}
fn read(file: &mut File, entry: &ArchiveEntry, cap: usize) -> Result<Vec<u8>> {
    if entry.plain > cap as u64 || entry.packed > cap as u64 {
        return Err(refusal(
            "read-only DEX member exceeds existing metadata envelope",
        ));
    }
    let mut out = Vec::new();
    out.try_reserve_exact(entry.plain as usize)
        .map_err(|_| refusal("read-only DEX member memory unavailable"))?;
    extract(file, entry, &mut out)?;
    Ok(out)
}
/// Inspect the same canonical APK index and CRC-checked root DEX bytes as
/// normal metadata tools; retain only a bounded declaration view. This
/// does not enlarge the actual managed APK import/ELF budgets.
pub fn inspect_dex_admission(path: &Path) -> Result<Vec<String>> {
    let (mut file, _) = armr_platform::host_files::open_regular(path, u64::MAX)?;
    let index = read_only_index(&mut file, InspectionLimits::default())?;
    if index.info.kind != ArchiveKind::Apk || !index.info.nested_apks.is_empty() {
        return Err(refusal(
            "DEX admission diagnosis requires one direct monolithic APK",
        ));
    }
    let manifest = index
        .entries
        .iter()
        .find(|e| e.name == "AndroidManifest.xml")
        .ok_or_else(|| refusal("missing root AndroidManifest.xml"))?;
    let m = crate::parse_binary_manifest(&read(&mut file, manifest, MANIFEST_CAP as usize)?)?;
    let roots = m.diagnostic_launcher_classes.as_deref().unwrap_or(&[]);
    let mut report=vec![format!("dex_apk_package={:?} version_code={:?} literal_launcher_targets={:?} resource_case_additional={} signature=not_checked_here",m.package,m.version_code,m.diagnostic_launcher_classes,index.additional_resource_spellings)];
    for policy in &m.diagnostic_launcher_policies {
        report.push(format!("dex_manifest_launcher_policy {policy}"));
    }
    match m.managed_probe_class() {
        Ok(owner) => report.push(format!(
            "manifest_managed_policy=admitted_literal_candidate class={owner:?}"
        )),
        Err(e) => report.push(format!(
            "manifest_managed_policy=refused reason={:?}",
            e.message
        )),
    }
    const NAMES: [&str; 4] = [
        "classes.dex",
        "classes2.dex",
        "classes3.dex",
        "classes4.dex",
    ];
    let count = index
        .entries
        .iter()
        .filter(|e| is_dex_file_name(&e.name))
        .count();
    if !(1..=NAMES.len()).contains(&count) {
        return Err(refusal(
            "root DEX count exceeds existing four-part managed route",
        ));
    }
    let mut total = 0usize;
    let mut parts = Vec::with_capacity(count);
    for name in &NAMES[..count] {
        let e = index
            .entries
            .iter()
            .find(|e| e.name == *name)
            .ok_or_else(|| refusal("noncontiguous canonical root DEX members"))?;
        let cost = usize::try_from(e.plain.max(e.packed))
            .map_err(|_| refusal("DEX metadata member size overflow"))?;
        total = total
            .checked_add(cost)
            .filter(|&n| n <= DEX_METADATA_FILE_CAP)
            .ok_or_else(|| {
                refusal("root DEX exceeds existing bounded aggregate source index envelope")
            })?;
        parts.push(read(&mut file, e, DEX_METADATA_FILE_CAP)?);
    }
    report.extend(sparse_dex_report(
        &parts.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        roots,
    )?);
    Ok(report)
}
