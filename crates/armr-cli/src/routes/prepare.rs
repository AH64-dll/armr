//! Stage a narrow native-only Android activity into an explicitly new local
//! library. Never auto-execute or silently reuse an existing saved game.
use armr_games::{Library, Result};
use armr_package::{
    inspect_native_inventory, inspect_native_virtual_preflight, ArchiveKind, InspectionLimits,
    NativeInventory,
};
use std::{ffi::OsString, fs, io::Write, path::Path};

pub(crate) fn prepare(args: &[OsString]) -> Result<()> {
    let usage = "Usage: armr prepare-native --trusted-local-apk APK NEW_LIBRARY [--presentation worker|owner|guest_owner]";
    if !matches!(args.len(), 3 | 5) || args[0] != "--trusted-local-apk" {
        return Err(usage.into());
    }
    let explicit_present = if args.len() == 5 {
        if args[3] != "--presentation" {
            return Err(usage.into());
        }
        match args[4].to_str() {
            Some(v @ ("worker" | "owner" | "guest_owner")) => Some(v),
            _ => return Err(usage.into()),
        }
    } else {
        None
    };
    let (apk, dest) = (Path::new(&args[1]), Path::new(&args[2]));
    let report = inspect_native_virtual_preflight(apk, InspectionLimits::default())
        .map_err(|e| e.message)?;
    let route = report.native_activity.ok_or_else(|| {
        format!(
            "No verified direct NativeActivity route; nothing prepared. {}",
            report
                .native_activity_refusal
                .as_deref()
                .unwrap_or("Unsupported archive")
        )
    })?;
    validate_package(&route.package)?;
    let present = explicit_present.unwrap_or_else(|| automatic_presentation(apk));
    // The package and library names go into a strictly line-oriented profile.
    // The preflight validates the latter; no path or command from the user or
    // Android manifest is ever inserted into an executable or argument field.
    let profile = format!(
        "id=app\nname={}\ndriver=native_activity\npackage_name={}\nroot_lib={}\npayload_dir=payload\ndata_dir=saves\nrender_timeout=60\nheap_layout=compact\nheap_capacity_mib=512\nnative_activity_presentation={}\n",
        route.package,route.package,route.root_library,present);
    new_library(apk, dest, &profile, |_| Ok(()))?;
    println!("ARMR_NATIVE_PREPARED id=app package={:?} root={:?} entry={:?} presentation={} execution=not_attempted uploads=none signature=unverified",route.package,route.root_library,route.entry,present);
    println!("To run later, use the package’s Try-Local-APK helper. Only execute software you trust: this development host is not an Android security sandbox.");
    Ok(())
}

const ALLOWED_SYSTEM_NEEDED: &[&str] = &[
    "libc.so",
    "libm.so",
    "libdl.so",
    "liblog.so",
    "libandroid.so",
    "libGLESv1_CM.so",
    "libGLESv2.so",
    "libGLESv3.so",
    "libz.so",
    "libstdc++.so",
    "libjnigraphics.so",
    "libOpenSLES.so",
    "libmediandk.so",
    "libaaudio.so",
    "libnativewindow.so",
    "libsync.so",
];
const GLES_DRAW_CALLS: &[&str] = &[
    "glDrawArrays",
    "glDrawArraysInstanced",
    "glDrawArraysInstancedBaseInstance",
    "glDrawElements",
    "glDrawElementsBaseVertex",
    "glDrawElementsIndirect",
    "glDrawElementsInstanced",
    "glDrawElementsInstancedBaseInstance",
    "glDrawElementsInstancedBaseVertex",
    "glDrawElementsInstancedBaseVertexBaseInstance",
    "glDrawRangeElements",
    "glDrawRangeElementsBaseVertex",
];

fn automatic_presentation(apk: &Path) -> &'static str {
    match inspect_native_inventory(apk, true) {
        Ok(inventory) if eligible_for_owner_presentation(&inventory) => "owner",
        _ => "worker",
    }
}

fn eligible_for_owner_presentation(inventory: &NativeInventory) -> bool {
    if inventory.kind != ArchiveKind::Apk
        || inventory.dex_present
        || inventory.native_count != 1
        || inventory.modules.len() != 1
    {
        return false;
    }
    let module = &inventory.modules[0];
    if module.name.ends_with('…')
        || module.name.contains('/')
        || module.name.contains('\\')
        || !module.name.ends_with(".so")
    {
        return false;
    }
    let Ok(metadata) = &module.metadata else {
        return false;
    };
    if metadata.strong_imports.checked_add(metadata.weak_imports)
        != Some(metadata.import_labels.len())
        || metadata
            .needed_in_apk
            .len()
            .checked_add(metadata.needed_external.len())
            != Some(metadata.needed_count)
        || !metadata.needed_in_apk.is_empty()
        || !metadata.unsupported_relocations.is_empty()
        || metadata.static_tls
    {
        return false;
    }
    if metadata
        .import_labels
        .iter()
        .any(|(name, _, _)| name.ends_with('…'))
    {
        return false;
    }
    if metadata
        .needed_external
        .iter()
        .any(|name| name.ends_with('…') || !ALLOWED_SYSTEM_NEEDED.contains(&name.as_str()))
    {
        return false;
    }
    if metadata
        .import_labels
        .iter()
        .any(|(name, _, _)| forbidden_import(name))
    {
        return false;
    }
    let strong = |wanted: &str| {
        metadata
            .import_labels
            .iter()
            .any(|(name, weak, _)| !*weak && name.as_str() == wanted)
    };
    // glClear + glClearColor is itself an observable rendering path (no
    // glDraw* call is necessary); geometry draws are another positive signal.
    let paints = (strong("glClear") && strong("glClearColor"))
        || GLES_DRAW_CALLS.iter().any(|name| strong(name));
    paints
        && metadata.needed_external.iter().any(|d| {
            matches!(
                d.as_str(),
                "libGLESv1_CM.so" | "libGLESv2.so" | "libGLESv3.so"
            )
        })
}

fn forbidden_import(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("egl")
        || lower.starts_with("vk")
        || lower.contains("vulkan")
        || lower.starts_with("dl")
        || lower.starts_with("__dl")
        || lower.contains("dlopen")
        || lower.contains("dlsym")
        || lower.starts_with("__loader")
        || lower.contains("loader")
        || lower.contains("swapbuffers")
        || lower.contains("present")
        || (lower.starts_with("anativewindow")
            && !matches!(name, "ANativeWindow_getWidth" | "ANativeWindow_getHeight"))
        || lower.starts_with("ahardwarebuffer")
        || lower.starts_with("asurface")
}

/// Accept names only as display/profile values, never commands or paths.
fn validate_package(package: &str) -> Result<()> {
    if package.is_empty()
        || package.len() > 255
        || !package.split('.').all(|seg| {
            !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    {
        return Err("Android package name is not suitable for automatic profiling".into());
    }
    Ok(())
}
fn new_library(
    apk: &Path,
    dest: &Path,
    profile: &str,
    verify: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    // Create atomically, *never* create_dir_all the destination. Existing
    // installations, symlinks, saves and unrelated files are left alone.
    let mut create_new = fs::DirBuilder::new();
    create_new.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        create_new.mode(0o700);
    }
    create_new.create(dest).map_err(|e| {
        format!(
            "Choose a new library directory whose parent already exists. {}: {e}",
            dest.display()
        )
    })?;
    let stage = || -> Result<()> {
        fs::create_dir(dest.join("games")).map_err(|e| e.to_string())?;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dest.join("games/app.profile"))
            .map_err(|e| e.to_string())?;
        f.write_all(profile.as_bytes())
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())?;
        // Import reopens this profile read-only. On Windows its share mode
        // excludes writable handles, including our own after sync_all.
        drop(f);
        let lib = Library::at(dest);
        armr_games::import(&lib, "app", apk, false)?;
        let p = lib.profile("app")?;
        if !p.imported() {
            return Err("Importer exited without a complete Android payload".into());
        }
        verify(&p.payload)
    };
    stage().map_err(|e|format!("Preparation failed: {e}. The new partial directory {} was left for inspection; nothing ran.",dest.display()))?;
    Ok(())
}
/// Non-executing preparation for a single owned mixed Activity. Normal Java
/// preparation and the ordinary native route remain separate.
fn prepare_mixed(apk: &Path, dest: &Path) -> Result<()> {
    let original =
        armr_package::owned_mixed_activity_auto_for_package(apk, None).map_err(|e| e.message)?;
    armr_dex::validate_program_with_jint_provider(&original.program).map_err(|e| e.message)?;
    let package = original
        .program
        .manifest_package
        .as_deref()
        .ok_or("Missing APK manifest identity; nothing prepared")?;
    validate_package(package)?;
    let class = &original.program.class;
    let profile = format!(
        "id=app\nname={package}\ndriver=managed_mixed_pilot\npackage_name={package}\nroot_lib=base.apk\npayload_dir=payload\ndata_dir=saves\n"
    );
    new_library(apk, dest, &profile, |payload| {
        let staged = armr_package::owned_mixed_activity_auto_for_package(
            &payload.join("base.apk"),
            Some(package),
        )
        .map_err(|e| e.message)?;
        armr_dex::validate_program_with_jint_provider(&staged.program).map_err(|e| e.message)?;
        if staged.program.class != *class
            || staged.program.version != original.program.version
            || staged.logical_name != original.logical_name
            || staged.dex != original.dex
            || staged.extra_dex != original.extra_dex
            || staged.elf != original.elf
            || staged.dependencies != original.dependencies
            || staged.binding_roots != original.binding_roots
        {
            return Err("Staged mixed Activity identity/layout changed; no code was run".into());
        }
        Ok(())
    })?;
    println!("ARMR_MIXED_PREPARED id=app package={package:?} activity={class:?} driver=managed_mixed_pilot execution=not_attempted display=none uploads=none");
    println!("Run separately with armr run app --trusted-owned-mixed-apk from this library. Preparation does not establish runtime compatibility.");
    Ok(())
}

pub(crate) fn prepare_managed(args: &[OsString]) -> Result<()> {
    if args
        .first()
        .is_some_and(|a| a == "--trusted-owned-mixed-apk")
    {
        if args.len() != 3 {
            return Err(
                "Usage: armr prepare-managed --trusted-owned-mixed-apk APK NEW_LIBRARY".into(),
            );
        }
        return prepare_mixed(Path::new(&args[1]), Path::new(&args[2]));
    }
    if args.len() != 3 || args[0] != "--trusted-owned-apk" {
        return Err("Usage: armr prepare-managed --trusted-owned-apk APK NEW_LIBRARY".into());
    }
    let (apk, dest) = (Path::new(&args[1]), Path::new(&args[2]));
    let identity = armr_dex::inspect_owned_identity_layout(apk).map_err(|e| {
        format!(
            "No supported headless Java Activity layout; nothing prepared. {}",
            e.message
        )
    })?;
    let (package, class, methods) = (&identity.0, &identity.1, identity.2);
    validate_package(package)?;
    let profile=format!("id=app\nname={package}\ndriver=managed_pilot\npackage_name={package}\nroot_lib=base.apk\npayload_dir=payload\ndata_dir=saves\n");
    new_library(apk, dest, &profile, |payload| {
        let staged = armr_dex::inspect_owned_identity_layout(&payload.join("base.apk"))
            .map_err(|e| e.message)?;
        if staged != identity {
            return Err("Staged Activity identity/layout changed; no code was run".into());
        }
        Ok(())
    })?;
    println!("ARMR_MANAGED_PREPARED id=app package={package:?} activity={class:?} checked_method_bodies={methods} execution=not_attempted display=none uploads=none");
    println!("Run separately with the Try-Managed-APK helper. Admission does not establish Android UI or service support.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use armr_package::{NativeInventoryItem, NativeMetadata};

    fn metadata(
        imports: &[(&str, bool)],
        needed_in_apk: &[&str],
        needed_external: &[&str],
    ) -> NativeMetadata {
        NativeMetadata {
            needed_in_apk: needed_in_apk.iter().map(|s| (*s).to_string()).collect(),
            needed_external: needed_external.iter().map(|s| (*s).to_string()).collect(),
            needed_count: needed_in_apk.len() + needed_external.len(),
            strong_imports: imports.iter().filter(|(_, weak)| !*weak).count(),
            import_labels: imports
                .iter()
                .map(|(name, weak)| ((*name).to_string(), *weak, None))
                .collect(),
            weak_imports: imports.iter().filter(|(_, weak)| *weak).count(),
            unsupported_relocations: vec![],
            static_tls: false,
        }
    }

    fn inventory(metadata: NativeMetadata) -> NativeInventory {
        NativeInventory {
            kind: ArchiveKind::Apk,
            entries: 1,
            size_bytes: 1,
            dex_present: false,
            dex_root_member_count: 0,
            dex_root_plain_bytes: 0,
            dex_root_packed_bytes: 0,
            additional_case_resource_names: 0,
            dex_only_candidate: false,
            native_count: 1,
            modules: vec![NativeInventoryItem {
                name: "libsimple.so".into(),
                metadata: Ok(metadata),
            }],
        }
    }

    #[test]
    fn auto_owner_accepts_self_contained_strong_gles() {
        let imports = [
            ("glClear", false),
            ("glClearColor", false),
            ("ANativeWindow_getWidth", false),
            ("ANativeWindow_getHeight", false),
            ("pthread_create", false),
        ];
        let meta = metadata(
            &imports,
            &[],
            &["libc.so", "libm.so", "libdl.so", "libGLESv3.so"],
        );
        assert!(eligible_for_owner_presentation(&inventory(meta)));
    }

    #[test]
    fn auto_owner_falls_back_for_packaged_dso_forbidden_import_or_incomplete_inventory() {
        let base = [
            ("glClear", false),
            ("glClearColor", false),
            ("glDrawElements", false),
        ];
        assert!(!eligible_for_owner_presentation(&inventory(metadata(
            &base,
            &["libhelper.so"],
            &["libc.so", "libGLESv3.so"],
        ))));
        let egl = [base[0], base[1], base[2], ("eglSwapBuffers", false)];
        assert!(!eligible_for_owner_presentation(&inventory(metadata(
            &egl,
            &[],
            &["libc.so", "libGLESv3.so"],
        ))));
        let dl = [base[0], base[1], base[2], ("dlopen", false)];
        assert!(!eligible_for_owner_presentation(&inventory(metadata(
            &dl,
            &[],
            &["libc.so", "libGLESv3.so"],
        ))));
        let mut truncated = metadata(&base, &[], &["libc.so", "libGLESv3.so"]);
        truncated.import_labels.pop();
        assert!(!eligible_for_owner_presentation(&inventory(truncated)));
    }
}
