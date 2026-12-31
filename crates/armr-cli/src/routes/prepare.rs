//! Stage a narrow native-only Android activity into an explicitly new local
//! library. Never auto-execute or silently reuse an existing saved game.
use armr_games::{Library, Result};
use armr_package::{inspect_apk_preflight, InspectionLimits};
use std::{ffi::OsString, fs, io::Write, path::Path};

pub(crate) fn prepare(args: &[OsString]) -> Result<()> {
    let usage = "Usage: armr prepare-native --trusted-local-apk APK NEW_LIBRARY [--presentation worker|owner|guest_owner]";
    if !matches!(args.len(), 3 | 5) || args[0] != "--trusted-local-apk" {
        return Err(usage.into());
    }
    let present = if args.len() == 5 {
        if args[3] != "--presentation" {
            return Err(usage.into());
        }
        match args[4].to_str() {
            Some(v @ ("worker" | "owner" | "guest_owner")) => v,
            _ => return Err(usage.into()),
        }
    } else {
        "worker"
    };
    let (apk, dest) = (Path::new(&args[1]), Path::new(&args[2]));
    let report = inspect_apk_preflight(apk, InspectionLimits::default()).map_err(|e| e.message)?;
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
pub(crate) fn prepare_managed(args: &[OsString]) -> Result<()> {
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
