//! Read-only admission for one explicitly requested, locally owned diagnostic.
//! No staging, networking or native library loading on this path.
use crate::{
    archive::{
        managed_read_only_index, managed_read_only_index_auto_library,
        managed_read_only_index_with_library, ArchiveEntry, ArchiveKind,
    },
    dex_metadata::{managed_program_parts, managed_program_parts_with_native_jint, ManagedProgram},
    parse_binary_manifest,
    stage::extract,
    InspectionLimits,
};
use armr_jni::native::export_names;
use armr_types::{ArmrError, ErrorKind, Result};
use std::{collections::BTreeSet, path::Path};

/// Typed failure for non-executing static JNI ELF admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnedStaticJintExportError {
    Header,
    Dependency,
    Import,
    Hook,
    InvalidName,
    MissingEntry,
}

const OWNED_STATIC_JINT_BASE: u64 = 0x1000_0000;
const OWNED_STATIC_JINT_DESCRIPTOR: &str = "(I)I";
/// Bounded same-owner static JNI bindings per admitted single-library Activity.
pub const OWNED_STATIC_JINT_MAX_METHODS: usize = 8;

/// Validate one hook-free static `(I)I` JNI export without mapping or
/// executing the ELF. Returns the exact exported symbol selected by JNI
/// short-before-long lookup order.
pub fn owned_static_jint_export(
    elf: &[u8],
    owner: &str,
    method: &str,
) -> std::result::Result<Vec<u8>, OwnedStaticJintExportError> {
    owned_static_jint_export_addresses(elf, owner, &[method.to_owned()])?
        .into_iter()
        .next()
        .map(|(name, _)| name)
        .ok_or(OwnedStaticJintExportError::MissingEntry)
}

/// Validate one hook-free static JNI ELF once for 1..=8 same-Activity
/// static `(I)I` methods. Returns each exact JNI export name and its guest
/// virtual address in caller order. Prevalidates the exact executable
/// range; the runtime still checks the actual mapped code identity.
pub fn owned_static_jint_export_addresses(
    elf: &[u8],
    owner: &str,
    methods: &[String],
) -> std::result::Result<Vec<(Vec<u8>, u64)>, OwnedStaticJintExportError> {
    if methods.is_empty() || methods.len() > OWNED_STATIC_JINT_MAX_METHODS {
        return Err(OwnedStaticJintExportError::InvalidName);
    }
    let mut unique_methods = BTreeSet::new();
    for method in methods {
        if !unique_methods.insert(method.as_str()) {
            return Err(OwnedStaticJintExportError::InvalidName);
        }
    }
    let plan = armr_elf::LoadPlan::parse(elf, OWNED_STATIC_JINT_BASE)
        .map_err(|_| OwnedStaticJintExportError::Header)?;
    let dynamic = plan
        .dynamic()
        .map_err(|_| OwnedStaticJintExportError::Header)?;
    if !dynamic.needed().is_empty() {
        return Err(OwnedStaticJintExportError::Dependency);
    }
    let relocated = dynamic
        .relocate(|_| None)
        .map_err(|_| OwnedStaticJintExportError::Import)?;
    if !relocated.initializers().is_empty() || !relocated.finalizers().is_empty() {
        return Err(OwnedStaticJintExportError::Hook);
    }
    if dynamic.export(b"JNI_OnLoad").is_some() || dynamic.export(b"JNI_OnUnload").is_some() {
        return Err(OwnedStaticJintExportError::Hook);
    }
    let mut exports = Vec::with_capacity(methods.len());
    let mut unique_exports = BTreeSet::new();
    for method in methods {
        let names = export_names(owner, method.as_str(), OWNED_STATIC_JINT_DESCRIPTOR, true)
            .map_err(|_| OwnedStaticJintExportError::InvalidName)?;
        let (candidate, address) = [names.short, names.long]
            .into_iter()
            .find_map(|name| {
                dynamic
                    .export(name.as_bytes())
                    .map(|address| (name, address))
            })
            .ok_or(OwnedStaticJintExportError::MissingEntry)?;
        if address & 3 != 0 || plan.read(address, &mut [0; 4], armr_elf::EXECUTE).is_err() {
            return Err(OwnedStaticJintExportError::Header);
        }
        let bytes = candidate.into_bytes();
        if !unique_exports.insert(bytes.clone()) {
            return Err(OwnedStaticJintExportError::InvalidName);
        }
        exports.push((bytes, address));
    }
    Ok(exports)
}

/// Per-selected-library / mixed payload ceiling, not a whole-archive limit.
pub const MANAGED_APK_BYTES: u64 = 8 * 1024 * 1024;
/// Previous compact-container bound, retained for existing API consumers.
pub const MANAGED_APK_ENTRIES: usize = 128;

/// Bounded archive envelope for large ordinary APK containers. Unused assets
/// remain indexed metadata only and are never decompressed or retained.
pub const MANAGED_APK_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
pub const MANAGED_APK_ARCHIVE_ENTRIES: usize = 16_384;
pub const MANAGED_APK_CENTRAL_BYTES: usize = 8 * 1024 * 1024;
pub const MANAGED_APK_ADVERTISED_BYTES: u64 = 1024 * 1024 * 1024;

fn managed_apk_archive_limits() -> InspectionLimits {
    InspectionLimits {
        max_entries: MANAGED_APK_ARCHIVE_ENTRIES,
        max_central_bytes: MANAGED_APK_CENTRAL_BYTES,
        max_advertised_unpacked_bytes: MANAGED_APK_ADVERTISED_BYTES,
    }
}

/// Actual managed program plus original DEX and selected ARM64 ELF bytes from
/// one opened APK handle for the opt-in mixed route.
pub struct OwnedMixedActivity {
    pub program: ManagedProgram,
    pub dex: Vec<u8>,
    pub elf: Vec<u8>,
    pub logical_name: String,
}

struct OwnedNativePayload {
    dex: Vec<u8>,
    elf: Vec<u8>,
    logical_name: String,
}

#[derive(Clone, Copy)]
enum ManagedLibraryRequest<'a> {
    None,
    Named(&'a str),
    Auto,
}

pub(crate) fn managed_library_member(logical_name: &str) -> Option<String> {
    if logical_name.is_empty()
        || matches!(logical_name, "." | "..")
        || logical_name.len() > 240
        || !logical_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b'.'))
    {
        return None;
    }
    Some(format!("lib/arm64-v8a/lib{logical_name}.so"))
}

fn select_managed_library<'a>(items: &'a [ArchiveEntry], target: &str) -> Result<&'a ArchiveEntry> {
    let mut found = None;
    for entry in items {
        if entry.name.eq_ignore_ascii_case(target) {
            if entry.name != target {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    "managed APK ARM64 library name does not match exact case",
                ));
            }
            if found.is_some() {
                return Err(ArmrError::new(
                    ErrorKind::Unsupported,
                    "managed APK has duplicate ARM64 library entries",
                ));
            }
            found = Some(entry);
        }
    }
    found.ok_or_else(|| {
        ArmrError::new(
            ErrorKind::Unsupported,
            "managed APK has no requested ARM64 library",
        )
    })
}

fn widget_resource_id_setter(class: &str, name: &str, signature: &str) -> bool {
    matches!(class, "android/widget/TextView" | "android/widget/EditText")
        && name == "setText"
        && signature == "(I)V"
}
pub fn owned_managed_activity(path: &Path) -> Result<ManagedProgram> {
    owned_managed_activity_for_package(path, None)
}
/// Check the manifest and code on the same opened APK. Import and launch can
/// pin a profile's package without a second file read or path race.
pub fn owned_managed_activity_for_package(
    path: &Path,
    expected: Option<&str>,
) -> Result<ManagedProgram> {
    owned_managed_activity_common(path, expected, ManagedLibraryRequest::None)
        .map(|(program, _)| program)
}

fn finish_mixed_activity(
    program: ManagedProgram,
    payload: Option<OwnedNativePayload>,
) -> Result<OwnedMixedActivity> {
    let payload = payload.ok_or_else(|| {
        ArmrError::new(
            ErrorKind::Unsupported,
            "managed mixed APK did not yield native payload bytes",
        )
    })?;
    Ok(OwnedMixedActivity {
        program,
        dex: payload.dex,
        elf: payload.elf,
        logical_name: payload.logical_name,
    })
}

pub fn owned_mixed_activity_for_package(
    path: &Path,
    expected: Option<&str>,
    logical_library: &str,
) -> Result<OwnedMixedActivity> {
    let (program, payload) = owned_managed_activity_common(
        path,
        expected,
        ManagedLibraryRequest::Named(logical_library),
    )?;
    finish_mixed_activity(program, payload)
}

/// Discover exactly one canonical direct ARM64 library from the same opened
/// bounded APK handle. Ambiguity or anomalous ARM64 paths are rejected.
pub fn owned_mixed_activity_auto_for_package(
    path: &Path,
    expected: Option<&str>,
) -> Result<OwnedMixedActivity> {
    let (program, payload) =
        owned_managed_activity_common(path, expected, ManagedLibraryRequest::Auto)?;
    finish_mixed_activity(program, payload)
}

fn owned_managed_activity_common(
    path: &Path,
    expected: Option<&str>,
    selection: ManagedLibraryRequest<'_>,
) -> Result<(ManagedProgram, Option<OwnedNativePayload>)> {
    let fail = |why| ArmrError::new(ErrorKind::Unsupported, why);
    let named_member = match selection {
        ManagedLibraryRequest::Named(name) => Some(
            managed_library_member(name)
                .ok_or_else(|| fail("managed APK logical ARM64 library name is invalid"))?,
        ),
        ManagedLibraryRequest::None | ManagedLibraryRequest::Auto => None,
    };
    // Inspect size on the already-open handle; the bounded index seeks within
    // this container, and only selected members are ever decompressed.
    let (mut f, size) = armr_platform::host_files::open_regular(path, u64::MAX)?;
    if size as u64 > MANAGED_APK_ARCHIVE_BYTES {
        return Err(fail(
            "managed APK archive exceeds the 512 MiB file envelope",
        ));
    }
    let limits = managed_apk_archive_limits();
    let (info, items, library_member) = match selection {
        ManagedLibraryRequest::None => {
            let (info, items) = managed_read_only_index(&mut f, limits)?;
            (info, items, None)
        }
        ManagedLibraryRequest::Named(_) => {
            let target = named_member
                .ok_or_else(|| fail("managed APK logical ARM64 library name is invalid"))?;
            let (info, items) = managed_read_only_index_with_library(&mut f, limits, &target)?;
            (info, items, Some(target))
        }
        ManagedLibraryRequest::Auto => {
            let (info, items, target) = managed_read_only_index_auto_library(&mut f, limits)?;
            (info, items, Some(target))
        }
    };
    // Default admission leaves lib/ members inert. The opt-in mixed route
    // extracts one exact requested ARM64 library under the same index budget;
    // the real driver validates and consumes those bytes.
    if info.kind != ArchiveKind::Apk || !info.nested_apks.is_empty() {
        return Err(fail(
            "managed route needs a direct Android APK without nested APKs",
        ));
    }
    const DEX_NAMES: [&str; 4] = [
        "classes.dex",
        "classes2.dex",
        "classes3.dex",
        "classes4.dex",
    ];
    let count = items
        .iter()
        .filter(|e| crate::archive::ascii_case_insensitive_ends_with(e.name.as_str(), ".dex"))
        .count();
    if !(1..=DEX_NAMES.len()).contains(&count)
        || !DEX_NAMES[..count]
            .iter()
            .all(|&n| items.iter().filter(|e| e.name == n).count() == 1)
    {
        return Err(fail(
            "managed APK needs 1–4 contiguous, canonical root DEX entries",
        ));
    }
    if library_member.is_some() && count != 1 {
        return Err(fail("mixed managed APK needs exactly one root DEX"));
    }
    let library_plain = match library_member.as_deref() {
        Some(target) => {
            let entry = select_managed_library(&items, target)?;
            if entry.plain > MANAGED_APK_BYTES || entry.packed > MANAGED_APK_BYTES {
                return Err(fail("managed ARM64 library exceeds the 8 MiB budget"));
            }
            Some(entry.plain)
        }
        None => None,
    };
    let mut read = |name: &str| -> Result<Vec<u8>> {
        let e = items
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| fail("managed APK has no manifest or classes.dex"))?;
        let limit = if DEX_NAMES.contains(&name) {
            4 * 1024 * 1024
        } else if library_member.as_deref() == Some(name) {
            MANAGED_APK_BYTES
        } else {
            1024 * 1024
        };
        if e.plain > limit || e.packed > limit {
            return Err(fail("managed APK member exceeds diagnostic size limit"));
        }
        let mut out = Vec::with_capacity(e.plain as usize);
        extract(&mut f, e, &mut out)?;
        Ok(out)
    };
    let mut m = parse_binary_manifest(&read("AndroidManifest.xml")?)?;
    if expected.is_some_and(|p| p != m.package) {
        return Err(fail(
            "managed APK package name does not match the selected profile",
        ));
    }
    let total: u64 = items
        .iter()
        .filter(|e| DEX_NAMES.contains(&e.name.as_str()))
        .map(|e| e.plain)
        .sum();
    if total > 6 * 1024 * 1024 {
        return Err(fail("managed DEX pool exceeds total uncompressed budget"));
    }
    if let Some(library_plain) = library_plain {
        let manifest_plain = items
            .iter()
            .find(|e| e.name == "AndroidManifest.xml")
            .map_or(0, |e| e.plain);
        let selected = manifest_plain
            .checked_add(total)
            .and_then(|size| size.checked_add(library_plain));
        if selected.is_none_or(|size| size > MANAGED_APK_BYTES) {
            return Err(fail(
                "managed mixed APK selected manifest, DEX and library exceed 8 MiB",
            ));
        }
    }
    let parts = DEX_NAMES[..count]
        .iter()
        .map(|n| read(n))
        .collect::<Result<Vec<_>>>()?;
    let mut program = {
        let refs = parts.iter().map(Vec::as_slice).collect::<Vec<_>>();
        if library_member.is_some() {
            managed_program_parts_with_native_jint(&refs, m.managed_probe_class()?)?
        } else {
            managed_program_parts(&refs, m.managed_probe_class()?)?
        }
    };
    // Do not reject an unrelated Activity merely because its base contains a
    // table with configurations not used by this narrow managed interpreter.
    let uses_table = program
        .used_calls
        .iter()
        .map(|&id| &program.refs[id])
        .any(|r| {
            matches!(
                r.name.as_str(),
                "getResources" | "getString" | "getInteger" | "getBoolean"
            ) && (matches!(
                r.class.as_str(),
                "android/content/Context"
                    | "android/app/Activity"
                    | "android/content/res/Resources"
            ) || r.class == program.class)
        });
    let uses_widget_resource = program
        .used_calls
        .iter()
        .map(|&id| &program.refs[id])
        .any(|r| widget_resource_id_setter(&r.class, &r.name, &r.signature));
    let needs_layout = program
        .used_calls
        .iter()
        .map(|&id| &program.refs[id])
        .any(|r| {
            r.name == "getLayoutInflater" || (r.name == "setContentView" && r.signature == "(I)V")
        });
    let needs_version_name = program
        .fields
        .iter()
        .any(|f| matches!(f, crate::ManagedField::PackageVersionName));
    let version_name_reference = needs_version_name && m.version_name_resource.is_some();
    if (uses_table || needs_layout || uses_widget_resource || version_name_reference)
        && items.iter().any(|e| e.name == "resources.arsc")
    {
        let resources = crate::resources::parse_resources_with_layouts(
            &read("resources.arsc")?,
            &m.package,
            needs_layout,
        )?;
        if needs_layout {
            let mut total = 0u64;
            for name in resources.layout_files() {
                let Some(entry) = items.iter().find(|entry| entry.name == name) else {
                    // The actual selected resource still fails explicitly if
                    // its exact entry is missing; never fall back by case.
                    continue;
                };
                total += entry.plain;
                if program.layouts.len() >= 32
                    || entry.plain > 64 * 1024
                    || entry.packed > 64 * 1024
                    || total > 512 * 1024
                {
                    return Err(fail("managed layout pool exceeds budget"));
                }
                program.layouts.insert(name.to_owned(), read(name)?);
            }
        }
        if version_name_reference {
            m.resolve_resource_metadata(&resources);
        }
        program.resources = Some(resources);
    }
    program.version_name = m.version_name.clone();
    program.version_name_unresolved =
        m.version_name_resource.is_some() && program.version_name.is_none();
    program.manifest_min_sdk = m.effective_min_sdk().map(|value| value as i32);
    program.manifest_target_sdk = m.effective_target_sdk().map(|value| value as i32);
    program.version = (u64::from(m.version_code_major.unwrap_or(0)) << 32)
        | u64::from(m.version_code.unwrap_or(0));
    program.explicit_window_theme = m.explicit_theme;
    program.manifest_package = Some(m.package);
    let native = if let Some(target) = library_member.as_deref() {
        if !(1..=OWNED_STATIC_JINT_MAX_METHODS).contains(&program.native_jint.len()) {
            return Err(fail(
                "mixed managed APK needs one to eight declared static native (I)I methods",
            ));
        }
        let mut methods = Vec::with_capacity(program.native_jint.len());
        for &native_id in &program.native_jint {
            let declaration = program.refs.get(native_id).ok_or_else(|| {
                fail("mixed managed APK has an invalid native declaration reference")
            })?;
            if declaration.class != program.class
                || declaration.signature != OWNED_STATIC_JINT_DESCRIPTOR
            {
                return Err(fail(
                    "mixed managed APK native declaration is not app-owned static (I)I",
                ));
            }
            methods.push(declaration.name.clone());
        }
        let elf = read(target)?;
        let _exports = owned_static_jint_export_addresses(&elf, &program.class, &methods).map_err(
            |error| {
                fail(match error {
                    OwnedStaticJintExportError::Header => {
                        "managed ARM64 ELF header, dynamic table, or export address is invalid"
                    }
                    OwnedStaticJintExportError::Dependency => {
                        "managed ARM64 ELF declares external dependencies"
                    }
                    OwnedStaticJintExportError::Import => {
                        "managed ARM64 ELF has unresolved imports or relocations"
                    }
                    OwnedStaticJintExportError::Hook => {
                        "managed ARM64 ELF has unsupported hooks or initializers"
                    }
                    OwnedStaticJintExportError::InvalidName => {
                        "managed ARM64 ELF JNI method list or export name is invalid"
                    }
                    OwnedStaticJintExportError::MissingEntry => {
                        "managed ARM64 ELF has no exact static JNI export"
                    }
                })
            },
        )?;
        let dex = parts
            .into_iter()
            .next()
            .ok_or_else(|| fail("mixed managed APK needs exactly one root DEX"))?;
        let logical_name = target
            .strip_prefix("lib/arm64-v8a/lib")
            .and_then(|name| name.strip_suffix(".so"))
            .ok_or_else(|| fail("managed mixed APK library member is not canonical"))?
            .to_owned();
        Some(OwnedNativePayload {
            dex,
            elf,
            logical_name,
        })
    } else {
        None
    };
    Ok((program, native))
}

#[cfg(test)]
mod tests {
    use super::{
        managed_apk_archive_limits, managed_library_member, select_managed_library,
        widget_resource_id_setter, MANAGED_APK_ADVERTISED_BYTES, MANAGED_APK_ARCHIVE_BYTES,
        MANAGED_APK_ARCHIVE_ENTRIES, MANAGED_APK_BYTES, MANAGED_APK_CENTRAL_BYTES,
        MANAGED_APK_ENTRIES,
    };
    use crate::archive::{discover_managed_library, ArchiveEntry};

    #[test]
    fn managed_archive_envelope_is_separate_from_payload_budgets() {
        let limits = managed_apk_archive_limits();
        assert_eq!(MANAGED_APK_BYTES, 8 * 1024 * 1024);
        assert_eq!(MANAGED_APK_ENTRIES, 128);
        assert_eq!(MANAGED_APK_ARCHIVE_BYTES, 512 * 1024 * 1024);
        assert_eq!(limits.max_entries, MANAGED_APK_ARCHIVE_ENTRIES);
        assert_eq!(limits.max_entries, 16_384);
        assert!(limits.max_entries > MANAGED_APK_ENTRIES);
        assert_eq!(limits.max_central_bytes, MANAGED_APK_CENTRAL_BYTES);
        assert_eq!(limits.max_central_bytes, 8 * 1024 * 1024);
        assert_eq!(
            limits.max_advertised_unpacked_bytes,
            MANAGED_APK_ADVERTISED_BYTES
        );
        assert_eq!(limits.max_advertised_unpacked_bytes, 1024 * 1024 * 1024);
    }

    #[test]
    fn widget_resource_id_setter_accepts_only_exact_id_overloads() {
        assert!(widget_resource_id_setter(
            "android/widget/TextView",
            "setText",
            "(I)V"
        ));
        assert!(widget_resource_id_setter(
            "android/widget/EditText",
            "setText",
            "(I)V"
        ));
        for (class, name, signature) in [
            (
                "android/widget/TextView",
                "setText",
                "(Ljava/lang/CharSequence;)V",
            ),
            ("android/widget/EditText", "setText", "(I)Z"),
            ("android/widget/Button", "setText", "(I)V"),
            ("android/widget/EditText", "append", "(I)V"),
        ] {
            assert!(
                !widget_resource_id_setter(class, name, signature),
                "{class} {name}{signature}"
            );
        }
    }

    fn archive_entry(name: &str) -> ArchiveEntry {
        ArchiveEntry {
            name: name.to_owned(),
            method: 0,
            offset: 0,
            packed: 0,
            plain: 0,
            crc: 0,
        }
    }

    #[test]
    fn managed_auto_discovery_requires_one_canonical_arm64_library() {
        let none = [
            archive_entry("lib/armeabi-v7a/libfoo.so"),
            archive_entry("lib/x86_64/libbar.so"),
            archive_entry("classes.dex"),
        ];
        assert!(discover_managed_library(&none).is_err());
        let one = [
            archive_entry("lib/armeabi-v7a/libother.so"),
            archive_entry("lib/arm64-v8a/libchosen.so"),
        ];
        assert_eq!(
            discover_managed_library(&one).unwrap(),
            "lib/arm64-v8a/libchosen.so"
        );
        let two = [
            archive_entry("lib/arm64-v8a/libtwo.so"),
            archive_entry("lib/arm64-v8a/libone.so"),
        ];
        assert!(discover_managed_library(&two).is_err());
        let wrong_case = [archive_entry("lib/ARM64-v8a/libone.so")];
        assert!(discover_managed_library(&wrong_case).is_err());
        let noncanonical = [archive_entry("lib/arm64-v8a/libone.SO")];
        assert!(discover_managed_library(&noncanonical).is_err());
    }

    #[test]
    fn mixed_library_request_is_exact_case_rooted_and_single() {
        for bad in ["", ".", "..", "a/b", "a\\b", "a:b"] {
            assert!(managed_library_member(bad).is_none(), "{bad}");
        }
        let target = managed_library_member("arithmetic").unwrap();
        assert_eq!(target, "lib/arm64-v8a/libarithmetic.so");
        let exact = [archive_entry(&target)];
        assert!(select_managed_library(&exact, &target).is_ok());
        let wrong = [archive_entry("lib/arm64-v8a/libother.so")];
        assert!(select_managed_library(&wrong, &target).is_err());
        let wrong_case = [archive_entry("lib/arm64-v8a/libArithmetic.so")];
        assert!(select_managed_library(&wrong_case, &target).is_err());
        let alias = [
            archive_entry(&target),
            archive_entry("lib/arm64-v8a/libArithmetic.so"),
        ];
        assert!(select_managed_library(&alias, &target).is_err());
        let duplicate = [archive_entry(&target), archive_entry(&target)];
        assert!(select_managed_library(&duplicate, &target).is_err());
        let wrong_root = [archive_entry("assets/lib/arm64-v8a/libarithmetic.so")];
        assert!(select_managed_library(&wrong_root, &target).is_err());
    }
}
