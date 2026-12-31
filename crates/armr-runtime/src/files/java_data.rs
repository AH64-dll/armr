//! Create only app-scoped Android data directories under the launcher's
//! writable /data capability. Native/Java callers share the same backing files.
use super::*;

/// Names that can be represented on both supported host filesystems. Reject
/// Windows device aliases, stream syntax, trailing dots/spaces and traversal.
pub(crate) fn portable_java_component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || matches!(name, "." | "..")
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return false;
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !((base.starts_with("COM") || base.starts_with("LPT"))
        && matches!(
            &base[3..],
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        ))
}

pub(super) fn private_dir_builder() -> cap_std::fs::DirBuilder {
    let mut builder = cap_std::fs::DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    {
        use cap_std::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
}

/// Resolve ordinary directories one component at a time under an existing
/// capability. Symlinks are never accepted as parents. Optional creation is
/// limited to direct children, and every child stays a directory capability.
pub(super) fn open_private_chain(root: &Dir, path: &str, create: bool) -> io::Result<Dir> {
    let mut dir = root.try_clone()?;
    if path == "." {
        return Ok(dir);
    }
    for component in path.split('/') {
        if !portable_java_component(component) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        match dir.symlink_metadata(component) {
            Ok(meta) if !meta.is_dir() || meta.is_symlink() => {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(_) => {}
            Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
                if let Err(e) = dir.create_dir_with(component, &private_dir_builder()) {
                    if e.kind() != io::ErrorKind::AlreadyExists {
                        return Err(e);
                    }
                }
                let meta = dir.symlink_metadata(component)?;
                if !meta.is_dir() || meta.is_symlink() {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
            }
            Err(e) => return Err(e),
        }
        dir = dir.open_dir(component)?;
    }
    Ok(dir)
}

impl Files {
    /// The virtual external Android directory is scoped to the exact /data
    /// mount. Do not report mounted storage for a missing/ambient host path.
    pub(crate) fn java_external_storage_state(&self) -> &'static str {
        match self.location("/data") {
            Ok(loc)
                if loc.mount.prefix == "/data"
                    && loc.mount.dir.metadata(loc.path).is_ok_and(|m| m.is_dir()) =>
            {
                if loc.mount.writable {
                    "mounted"
                } else {
                    "mounted_ro"
                }
            }
            _ => "unmounted",
        }
    }
    pub(crate) fn ensure_java_data_directory(&self, path: &str) -> bool {
        if path.len() > self.max_path as usize
            || !(path.starts_with("/data/data/") || path.starts_with("/data/Android/data/"))
        {
            return false;
        }
        let Ok(loc) = self.location(path) else {
            return false;
        };
        // Never fall back to a broad root mount or the read-only APK payload.
        if loc.mount.prefix != "/data" || !loc.mount.writable || loc.path == "." {
            return false;
        }
        open_private_chain(&loc.mount.dir, loc.path, true).is_ok()
    }
}
