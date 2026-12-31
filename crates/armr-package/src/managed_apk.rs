//! Read-only admission for one explicitly requested, locally owned diagnostic.
//! No staging, networking or native library loading on this path.
use crate::{
    archive::{managed_read_only_index, ArchiveKind},
    dex_metadata::{managed_program_parts, ManagedProgram},
    parse_binary_manifest,
    stage::extract,
    InspectionLimits,
};
use armr_types::{ArmrError, ErrorKind, Result};
use std::path::Path;
pub const MANAGED_APK_BYTES: u64 = 8 * 1024 * 1024;
pub const MANAGED_APK_ENTRIES: usize = 128;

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
    let fail = |why| ArmrError::new(ErrorKind::Unsupported, why);
    // Inspect size on the already-open handle; never read over the budget.
    let (mut f, size) = armr_platform::host_files::open_regular(path, u64::MAX)?;
    if size as u64 > MANAGED_APK_BYTES {
        return Err(fail("managed APK exceeds the 8 MiB file budget"));
    }
    let (info, items) = managed_read_only_index(
        &mut f,
        InspectionLimits {
            max_entries: MANAGED_APK_ENTRIES,
            max_central_bytes: 128 * 1024,
            max_advertised_unpacked_bytes: 8 * 1024 * 1024,
        },
    )?;
    // Bundled native libraries are inert here: lib/ members are never
    // extracted or loaded. Active DEX methods must have bodies and the managed
    // host-call set admits no native-loading or reflection path, so an unused
    // .so cannot be reached. Nested APKs are still rejected.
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
        .filter(|e| e.name.to_ascii_lowercase().ends_with(".dex"))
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
    let mut read = |name: &str| -> Result<Vec<u8>> {
        let e = items
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| fail("managed APK has no manifest or classes.dex"))?;
        let limit = if DEX_NAMES.contains(&name) {
            4 * 1024 * 1024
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
    let m = parse_binary_manifest(&read("AndroidManifest.xml")?)?;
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
    let parts = DEX_NAMES[..count]
        .iter()
        .map(|n| read(n))
        .collect::<Result<Vec<_>>>()?;
    let mut program = managed_program_parts(
        &parts.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        m.managed_probe_class()?,
    )?;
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
    if (uses_table || needs_layout || uses_widget_resource)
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
        program.resources = Some(resources);
    }
    program.version = (u64::from(m.version_code_major.unwrap_or(0)) << 32)
        | u64::from(m.version_code.unwrap_or(0));
    program.explicit_window_theme = m.explicit_theme;
    program.manifest_package = Some(m.package);
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::widget_resource_id_setter;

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
}
