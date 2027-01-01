//! Explicit bounded staging of one local, authorized APK. Never opens code or
//! overwrites an existing payload/data directory. A failed staging retains an
//! INCOMPLETE marker; only successful CRC/size checks create COMPLETE receipt.
//! The new staging root is private to this process under ordinary cooperative
//! local filesystem use, not safe against a malicious same-user process.
use crate::archive::{
    parse_archive, read_only_index, ArchiveEntry, ArchiveInfo, ArchiveKind, InspectionLimits,
    ReadOnlyIndex,
};
use armr_types::{ArmrError, ErrorKind, Result};
use flate2::bufread::DeflateDecoder;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
fn invalid(message: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, message)
}
fn create_root(path: &Path) -> Result<()> {
    let builder = fs::DirBuilder::new();
    #[cfg(unix)]
    let mut builder = builder;
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    Ok(())
}
fn create_path(root: &Path, name: &str) -> Result<PathBuf> {
    let path = root.join(name);
    let mut base = root.to_owned();
    if let Some(parent) = Path::new(name).parent() {
        for component in parent.components() {
            base.push(component);
            match fs::create_dir(&base) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let md = fs::symlink_metadata(&base)?;
                    if !md.is_dir() || md.file_type().is_symlink() {
                        return Err(invalid("non-directory in staging path"));
                    }
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        if md.file_attributes() & 0x400 != 0 {
                            return Err(invalid("reparse point in staging path"));
                        }
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(path)
}
fn stream(r: &mut impl Read, w: &mut impl Write, plain: u64, crc: u32) -> Result<()> {
    let mut hash = crc32fast::Hasher::new();
    let mut count = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        count = count
            .checked_add(n as u64)
            .ok_or_else(|| invalid("expansion overflow"))?;
        if count > plain {
            return Err(invalid("entry exceeds advertised uncompressed size"));
        }
        hash.update(&buf[..n]);
        w.write_all(&buf[..n])?;
    }
    if count != plain || hash.finalize() != crc {
        return Err(invalid("entry length or CRC mismatch"));
    }
    Ok(())
}
pub(crate) fn extract(f: &mut File, entry: &ArchiveEntry, out: &mut impl Write) -> Result<()> {
    f.seek(SeekFrom::Start(entry.offset))?;
    match entry.method {
        0 => {
            if entry.packed != entry.plain {
                return Err(invalid("stored entry sizes disagree"));
            }
            let mut input = (&mut *f).take(entry.packed);
            stream(&mut input, out, entry.plain, entry.crc)?;
            if input.limit() != 0 {
                return Err(invalid("truncated stored payload"));
            }
        }
        8 => {
            // Limit the physical compressed bytes and output size independently.
            let input = BufReader::new((&mut *f).take(entry.packed));
            let mut decoder = DeflateDecoder::new(input);
            stream(&mut decoder, out, entry.plain, entry.crc)?;
            if decoder.total_in() != entry.packed {
                return Err(invalid(
                    "deflate stream did not consume exact compressed payload",
                ));
            }
        }
        _ => {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                format!("ZIP method {} is not staged", entry.method),
            ))
        }
    }
    Ok(())
}
fn keep_entry(name: &str) -> bool {
    let mut p = name.split('/');
    // Match legacy ARM64-only staging. All non-library assets are retained.
    if p.next() == Some("lib") {
        p.next() == Some("arm64-v8a")
    } else {
        true
    }
}
fn is_virtual_asset(name: &str) -> bool {
    name.starts_with("assets/") || name.starts_with("res/")
}

/// Stage a case-distinct NativeActivity APK into private numbered asset files.
/// Returns `None`, without writing anything, when the archive has no aliases.
pub fn stage_virtual_native_payload(
    source: &Path,
    payload: &Path,
    limits: InspectionLimits,
) -> Result<Option<usize>> {
    // This helper writes only into the caller's not-yet-published import
    // transaction; never use it to alter an existing installed payload.
    let metadata = fs::symlink_metadata(payload)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(invalid("virtual asset staging refuses a reparse directory"));
        }
    }
    if !metadata.is_dir()
        || metadata.file_type().is_symlink()
        || fs::read_dir(payload)?.next().is_some()
    {
        return Err(invalid(
            "virtual asset staging requires an empty private payload",
        ));
    }
    let (mut file, _) = armr_platform::host_files::open_regular(source, u64::MAX)?;
    let (parsed, entries, aliases) =
        crate::archive::parse_virtual_native_archive(&mut file, limits)?;
    if aliases == 0 {
        return Ok(None);
    }
    if parsed.kind != ArchiveKind::Apk {
        return Err(ArmrError::new(
            ErrorKind::Unsupported,
            "plain APK required for virtual native asset staging",
        ));
    }
    // Re-establish the native-only manifest route from the currently open
    // archive before creating the backing namespace. The ordinary importer
    // separately checks the profile and verifies the staged ELF before publish.
    if !parsed.nested_apks.is_empty()
        || entries
            .iter()
            .any(|e| crate::native_activity::root_dex_candidate(&e.name))
    {
        return Err(invalid(
            "virtual native asset stage requires native-only monolithic APK",
        ));
    }
    let manifest_entry = entries
        .iter()
        .find(|e| e.name == "AndroidManifest.xml")
        .ok_or_else(|| invalid("missing native manifest"))?;
    if manifest_entry.plain > crate::native_activity::MANIFEST_CAP
        || manifest_entry.packed > crate::native_activity::MANIFEST_CAP
    {
        return Err(invalid("native manifest exceeds limit"));
    }
    let mut manifest_bytes = Vec::new();
    extract(&mut file, manifest_entry, &mut manifest_bytes)?;
    let mut manifest = crate::parse_binary_manifest(&manifest_bytes)?;
    if manifest.has_native_route_resources() {
        if let Some(table) = entries.iter().find(|e| e.name == "resources.arsc") {
            if table.plain <= crate::MAX_RESOURCE_TABLE as u64
                && table.packed <= crate::MAX_RESOURCE_TABLE as u64
            {
                let mut bytes = Vec::new();
                extract(&mut file, table, &mut bytes)?;
                let resources = crate::parse_package_resources(&bytes, &manifest.package)?;
                manifest.resolve_resource_metadata(&resources);
            }
        }
    }
    let route = manifest.native_activity_route()?;
    if !entries.iter().any(|e| e.name == route.root_library) {
        return Err(invalid("native route exact ARM64 image missing"));
    }
    // Validate every retained entry and construct the index before writing.
    let mut virtual_assets = BTreeMap::new();
    for e in &entries {
        if is_virtual_asset(&e.name) {
            if !matches!(e.method, 0 | 8) {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    "unsupported compression method",
                ));
            }
            if virtual_assets
                .insert(e.name.clone(), (e.method == 0, e.plain, e.crc))
                .is_some()
            {
                return Err(invalid("duplicate virtual asset name"));
            }
        } else if keep_entry(&e.name) {
            if crate::reserved_asset_index_path(&e.name) {
                return Err(invalid(
                    "Archive entry collides with reserved asset import receipt",
                ));
            }
            if !matches!(e.method, 0 | 8) {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    "unsupported compression method",
                ));
            }
        }
    }
    if virtual_assets.is_empty() {
        return Err(invalid("virtual aliases without virtual assets"));
    }
    let index = crate::VirtualAssetIndex::new(virtual_assets)
        .ok_or_else(|| invalid("invalid virtual asset index"))?;
    // Only numbered backing files are created under the private data directory.
    let data_root = payload.join(crate::VIRTUAL_ASSET_DATA_NAME);
    create_root(&data_root)?;
    let mut files_written = 0usize;
    for e in &entries {
        if !is_virtual_asset(&e.name) {
            continue;
        }
        let asset = index
            .get(&e.name)
            .ok_or_else(|| invalid("virtual asset index is missing an entry"))?;
        let target = data_root.join(asset.backing_name());
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)?;
        extract(&mut file, e, &mut output)?;
        output.sync_all()?;
        files_written = files_written
            .checked_add(1)
            .ok_or_else(|| invalid("too many staged files"))?;
    }
    for e in &entries {
        if is_virtual_asset(&e.name) || !keep_entry(&e.name) {
            continue;
        }
        let target = create_path(payload, &e.name)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)?;
        extract(&mut file, e, &mut output)?;
        output.sync_all()?;
        files_written = files_written
            .checked_add(1)
            .ok_or_else(|| invalid("too many staged files"))?;
    }
    // Publish the index only after every numbered data file is complete.
    let index_path = payload.join(crate::VIRTUAL_ASSET_INDEX_NAME);
    let mut receipt = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&index_path)?;
    receipt.write_all(&index.encode())?;
    receipt.sync_all()?;
    Ok(Some(files_written))
}

#[derive(Debug)]
pub struct StageReceipt {
    pub report: ArchiveInfo,
    pub files_written: usize,
    pub skipped_foreign: usize,
}
/// Stage a single APK. The caller must choose a new destination under a trusted
/// parent directory. No forced replace, split merging, profile repacking,
/// APK signature verification, network or code execution.
pub fn stage_apk(
    source: &Path,
    destination: &Path,
    limits: InspectionLimits,
) -> Result<StageReceipt> {
    let mut file = File::open(source)?;
    let (parsed, entries) = parse_archive(&mut file, limits)?;
    if parsed.kind != ArchiveKind::Apk {
        return Err(ArmrError::new(
            ErrorKind::Unsupported,
            "plain APK required; split bundle staging is not implemented",
        ));
    }
    // Reject unsupported methods before creating any destination.
    for e in entries.iter().filter(|e| keep_entry(&e.name)) {
        if crate::reserved_asset_index_path(&e.name) {
            return Err(invalid(
                "Archive entry collides with reserved asset import receipt",
            ));
        }
        if !matches!(e.method, 0 | 8) {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                "unsupported compression method",
            ));
        }
    }
    create_root(destination)?;
    let incomplete = destination.join("INCOMPLETE");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&incomplete)?
        .write_all(b"Unverified incomplete import. Never launch.\n")?;
    let payload = destination.join("payload");
    create_root(&payload)?;
    let (mut files_written, mut skipped_foreign) = (0, 0);
    let mut assets = crate::AssetIndexBuilder::default();
    for e in &entries {
        if !keep_entry(&e.name) {
            skipped_foreign += 1;
            continue;
        }
        let target = create_path(&payload, &e.name)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)?;
        extract(&mut file, e, &mut output)?;
        output.sync_all()?;
        assets.record(&e.name, e.method == 0, e.plain, e.crc);
        files_written += 1;
    }
    if let Some(data) = assets.encode() {
        let mut receipt = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(payload.join(crate::ASSET_INDEX_NAME))?;
        receipt.write_all(&data)?;
        receipt.sync_all()?;
    }
    let complete = destination.join("COMPLETE");
    let mut receipt = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&complete)?;
    writeln!(receipt,"files_crc_verified={files_written}\nforeign_abi_skipped={skipped_foreign}\napk_signature=unverified\ncode_execution=not_attempted")?;
    receipt.sync_all()?;
    // The marker was created exclusively in this staging directory by this call.
    fs::remove_file(incomplete)?;
    Ok(StageReceipt {
        report: parsed,
        files_written,
        skipped_foreign,
    })
}
/// Read and CRC-check the manifest and its bounded resource table if needed,
/// without extracting the APK or touching unrelated entries.
pub fn manifest_from_apk(source: &Path, limits: InspectionLimits) -> Result<crate::ManifestInfo> {
    let mut file = File::open(source)?;
    // Exact-name, in-memory metadata inspection only. AAPT's case-distinct
    // resource names must not prevent reading these unique root entries.
    let ReadOnlyIndex {
        info: report,
        entries,
        ..
    } = read_only_index(&mut file, limits)?;
    if report.kind != ArchiveKind::Apk {
        return Err(ArmrError::new(
            ErrorKind::Unsupported,
            "manifest requires a plain APK",
        ));
    }
    let m = entries
        .iter()
        .find(|e| e.name == "AndroidManifest.xml")
        .ok_or_else(|| invalid("manifest not found"))?;
    if m.plain > 8 * 1024 * 1024 || m.packed > 8 * 1024 * 1024 {
        return Err(invalid("manifest expansion limit"));
    }
    let mut bytes = Vec::new();
    extract(&mut file, m, &mut bytes)?;
    let mut manifest = crate::parse_binary_manifest(&bytes)?;
    if manifest.has_resource_metadata() {
        if let Some(table) = entries.iter().find(|entry| entry.name == "resources.arsc") {
            if table.plain <= crate::MAX_RESOURCE_TABLE as u64
                && table.packed <= crate::MAX_RESOURCE_TABLE as u64
            {
                let mut resource_bytes = Vec::new();
                extract(&mut file, table, &mut resource_bytes)?;
                if let Ok(resources) =
                    crate::parse_package_resources(&resource_bytes, &manifest.package)
                {
                    manifest.resolve_resource_metadata(&resources);
                }
            }
        }
    }
    // Unresolved references remain explicit and never become omitted/default.
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::DeflateEncoder, Compression};
    fn make_fixture(entries: &[(&str, &[u8], bool)], corrupt: bool) -> Vec<u8> {
        let mut local = vec![];
        let mut central = vec![];
        for (idx, (name, plain, compressed)) in entries.iter().enumerate() {
            let method = if *compressed { 8u16 } else { 0u16 };
            let payload = if *compressed {
                let mut e = DeflateEncoder::new(Vec::new(), Compression::default());
                e.write_all(plain).unwrap();
                e.finish().unwrap()
            } else {
                plain.to_vec()
            };
            let offset = local.len() as u32;
            let mut crc = crc32fast::hash(plain);
            if corrupt && idx == 0 {
                crc ^= 1;
            }
            let mut l = vec![0; 30];
            l[..4].copy_from_slice(b"PK\x03\x04");
            l[8..10].copy_from_slice(&method.to_le_bytes());
            l[14..18].copy_from_slice(&crc.to_le_bytes());
            l[18..22].copy_from_slice(&(payload.len() as u32).to_le_bytes());
            l[22..26].copy_from_slice(&(plain.len() as u32).to_le_bytes());
            l[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
            local.extend(l);
            local.extend(name.as_bytes());
            local.extend(&payload);
            let mut c = vec![0; 46];
            c[..4].copy_from_slice(b"PK\x01\x02");
            c[10..12].copy_from_slice(&method.to_le_bytes());
            c[16..20].copy_from_slice(&crc.to_le_bytes());
            c[20..24].copy_from_slice(&(payload.len() as u32).to_le_bytes());
            c[24..28].copy_from_slice(&(plain.len() as u32).to_le_bytes());
            c[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            c[42..46].copy_from_slice(&offset.to_le_bytes());
            central.extend(c);
            central.extend(name.as_bytes());
        }
        let off = local.len() as u32;
        let sz = central.len() as u32;
        local.extend(central);
        let mut e = vec![0; 22];
        e[..4].copy_from_slice(b"PK\x05\x06");
        for n in [8, 10] {
            e[n..n + 2].copy_from_slice(&(entries.len() as u16).to_le_bytes())
        }
        e[12..16].copy_from_slice(&sz.to_le_bytes());
        e[16..20].copy_from_slice(&off.to_le_bytes());
        local.extend(e);
        local
    }
    #[test]
    fn managed_selected_library_is_exact_and_default_projection_inert() {
        let dir =
            std::env::temp_dir().join(format!("armr-selected-lib-test-{}", std::process::id()));
        create_root(&dir).unwrap();
        let apk = dir.join("selected.apk");
        let files = vec![
            ("AndroidManifest.xml", b"fixture".as_slice(), false),
            ("classes.dex", b"metadata only".as_slice(), false),
            ("res/raw/sample.txt", b"kept".as_slice(), false),
            (
                "lib/arm64-v8a/libchosen.so",
                b"selected member".as_slice(),
                false,
            ),
            (
                "lib/arm64-v8a/libother.so",
                b"other ARM64 member".as_slice(),
                false,
            ),
            (
                "lib/armeabi-v7a/libchosen.so",
                b"other ABI member".as_slice(),
                false,
            ),
        ];
        fs::write(&apk, make_fixture(&files, false)).unwrap();
        let (_, ordinary) = crate::archive::managed_read_only_index(
            &mut File::open(&apk).unwrap(),
            InspectionLimits::default(),
        )
        .unwrap();
        assert!(ordinary.iter().all(|entry| !entry.name.starts_with("lib/")));
        assert!(ordinary.iter().any(|entry| entry.name == "classes.dex"));
        assert!(ordinary
            .iter()
            .any(|entry| entry.name == "res/raw/sample.txt"));

        let selected = "lib/arm64-v8a/libchosen.so";
        let (_, retained) = crate::archive::managed_read_only_index_with_library(
            &mut File::open(&apk).unwrap(),
            InspectionLimits::default(),
            selected,
        )
        .unwrap();
        let libraries = retained
            .iter()
            .filter(|entry| entry.name.starts_with("lib/"))
            .map(|entry| entry.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(libraries, vec![selected]);
        assert!(retained.iter().any(|entry| entry.name == "classes.dex"));
        assert!(retained
            .iter()
            .any(|entry| entry.name == "res/raw/sample.txt"));
        assert!(retained.iter().all(|entry| {
            entry.name != "lib/arm64-v8a/libother.so"
                && entry.name != "lib/armeabi-v7a/libchosen.so"
        }));
        assert!(crate::archive::managed_read_only_index_with_library(
            &mut File::open(&apk).unwrap(),
            InspectionLimits::default(),
            "lib/armeabi-v7a/libchosen.so",
        )
        .is_err());

        let missing = match crate::owned_mixed_activity_for_package(&apk, None, "missing") {
            Ok(_) => panic!("absent selected ARM64 library was admitted"),
            Err(error) => error,
        };
        assert_eq!(
            missing.message,
            "managed APK has no requested ARM64 library"
        );
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn distinct_resource_case_is_a_report_not_staging_permission() {
        let dir = std::env::temp_dir().join(format!("armr-case-name-test-{}", std::process::id()));
        create_root(&dir).unwrap();
        let apk = dir.join("resources.apk");
        let mut files = vec![
            ("AndroidManifest.xml", b"fixture".as_slice(), false),
            ("classes.dex", b"metadata only".as_slice(), false),
            ("res/AAA.xml", b"light".as_slice(), false),
            ("res/aaa.xml", b"dark".as_slice(), false),
            ("res/AaA.xml", b"wide".as_slice(), true),
        ];
        fs::write(&apk, make_fixture(&files, false)).unwrap();
        let info = crate::inspect_native_inventory(&apk, true).unwrap();
        assert_eq!((info.additional_case_resource_names, info.entries), (2, 5));
        assert!(info.dex_only_candidate && info.modules.is_empty());
        let (_, members) = crate::archive::managed_read_only_index(
            &mut File::open(&apk).unwrap(),
            InspectionLimits::default(),
        )
        .unwrap();
        for exact in ["res/AAA.xml", "res/aaa.xml", "res/AaA.xml"] {
            assert!(members.iter().any(|member| member.name == exact));
        }
        // The read-only manifest route actually reaches the requested root
        // bytes; this fixture intentionally is not valid Android binary XML.
        let expected = crate::parse_binary_manifest(b"fixture").unwrap_err();
        let actual = manifest_from_apk(&apk, InspectionLimits::default()).unwrap_err();
        assert_eq!(actual.kind, expected.kind);
        assert_eq!(actual.message, expected.message);
        // Unambiguous ARM64 libraries may also be CRC-inspected in memory.
        files.push((
            "lib/arm64-v8a/libexample.so",
            b"not an ELF".as_slice(),
            false,
        ));
        fs::write(&apk, make_fixture(&files, false)).unwrap();
        let mixed = crate::inspect_native_inventory(&apk, true).unwrap();
        assert_eq!(
            (mixed.native_count, mixed.additional_case_resource_names),
            (1, 2)
        );
        assert!(!mixed.dex_only_candidate);
        assert_eq!(mixed.modules.len(), 1);
        assert!(mixed.modules[0]
            .metadata
            .as_ref()
            .err()
            .is_some_and(|reason| reason.starts_with("ELF load plan:")));
        assert!(files.pop().is_some());
        fs::write(&apk, make_fixture(&files, false)).unwrap();
        assert!(stage_apk(&apk, &dir.join("staged"), InspectionLimits::default()).is_err());
        assert!(!dir.join("staged").exists());
        files.push(files[3]);
        fs::write(&apk, make_fixture(&files, false)).unwrap();
        assert!(crate::inspect_native_inventory(&apk, true).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn virtual_asset_policy_refuses_unsafe_aliases_and_preserves_dex_inventory() {
        let dir =
            std::env::temp_dir().join(format!("armr-virtual-stage-test-{}", std::process::id()));
        create_root(&dir).unwrap();
        let apk = dir.join("test.apk");
        let files = [
            ("AndroidManifest.xml", b"fixture".as_slice(), false),
            ("classes.dex", b"metadata only".as_slice(), false),
            ("assets/Dir/Name.bin", b"upper".as_slice(), false),
            ("assets/Dir/name.bin", b"lower".as_slice(), true),
            ("res/A.xml", b"upper-res".as_slice(), false),
            ("res/a.xml", b"lower-res".as_slice(), false),
        ];
        fs::write(&apk, make_fixture(&files, false)).unwrap();
        let info = crate::inspect_native_inventory(&apk, false).unwrap();
        assert_eq!(info.additional_case_resource_names, 2);
        assert_eq!(
            (info.dex_root_member_count, info.dex_root_plain_bytes),
            (1, 13)
        );
        let (archive, entries, count) = crate::archive::parse_virtual_native_archive(
            &mut File::open(&apk).unwrap(),
            InspectionLimits::default(),
        )
        .unwrap();
        assert_eq!(
            (archive.kind, entries.len(), count),
            (ArchiveKind::Apk, 6, 2)
        );
        assert!(stage_apk(&apk, &dir.join("strict"), InspectionLimits::default()).is_err());
        assert!(!dir.join("strict").exists());
        let staged = dir.join("staged");
        create_root(&staged).unwrap();
        assert!(stage_virtual_native_payload(&apk, &staged, InspectionLimits::default()).is_err());
        assert!(fs::read_dir(&staged).unwrap().next().is_none()); // actual native-only route required
        for name in [
            "assets/Dir/Name.bin",
            "assets/dir/other.bin",
            "ANDROIDMANIFEST.XML",
            ".ARMR-VIRTUAL-ASSETS-V1",
            "assets/Dir/../escape",
        ] {
            let mut rows = files.to_vec();
            rows.push((name, b"different".as_slice(), false));
            fs::write(&apk, make_fixture(&rows, false)).unwrap();
            assert!(
                crate::archive::parse_virtual_native_archive(
                    &mut File::open(&apk).unwrap(),
                    InspectionLimits::default()
                )
                .is_err(),
                "{name}"
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn original_staging_and_refusals() {
        let dir = std::env::temp_dir().join(format!(
            "armr-stage-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        create_root(&dir).unwrap();
        let apk = dir.join("owned.apk");
        let fixture = [
            (
                "AndroidManifest.xml",
                b"original fixture manifest".as_slice(),
                true,
            ),
            (
                "lib/arm64-v8a/libfixture.so",
                b"fixture, not loadable".as_slice(),
                false,
            ),
            ("lib/x86_64/unused.so", b"unused".as_slice(), true),
        ];
        fs::write(&apk, make_fixture(&fixture, false)).unwrap();
        let payload = dir.join("new");
        let receipt = stage_apk(&apk, &payload, InspectionLimits::default()).unwrap();
        assert_eq!((receipt.files_written, receipt.skipped_foreign), (2, 1));
        assert_eq!(
            fs::read(payload.join("payload/AndroidManifest.xml")).unwrap(),
            b"original fixture manifest"
        );
        assert!(payload.join("COMPLETE").is_file());
        assert!(!payload.join("INCOMPLETE").exists());
        assert!(!payload.join("payload/lib/x86_64/unused.so").exists());
        assert!(stage_apk(&apk, &payload, InspectionLimits::default()).is_err());
        fs::write(&apk, make_fixture(&fixture, true)).unwrap();
        let bad = dir.join("bad");
        assert!(stage_apk(&apk, &bad, InspectionLimits::default()).is_err());
        assert!(bad.join("INCOMPLETE").is_file());
        assert!(!bad.join("COMPLETE").exists());
        fs::write(&apk, make_fixture(&[("../escape", b"no", false)], false)).unwrap();
        assert!(stage_apk(&apk, &dir.join("unsafe"), InspectionLimits::default()).is_err());
        assert!(!dir.join("unsafe").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
