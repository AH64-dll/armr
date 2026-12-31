//! Java File mutations authorized only inside the selected game's own Android
//! private/internal or simulated external package directories. No ambient
//! host paths, mount roots, app payload, runtime preferences or recursive
//! deletion are available through this interface.
use super::{
    java_data::{open_private_chain, portable_java_component, private_dir_builder},
    *,
};

#[derive(Clone, Copy)]
pub(crate) enum JavaFileMutation {
    Mkdir,
    Mkdirs,
    CreateNew,
    Delete,
    Rename,
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn protected_component(name: &str) -> bool {
    name.to_ascii_lowercase().starts_with(".armr")
}

/// Protect the package roots, framework-managed directories themselves and
/// the binary preference store. A regular app file under FilesDir, Cache,
/// NoBackupDir, CodeCache, Databases, or a private custom directory may be
/// mutated normally. The application can request owned roots via Context.
fn private_relative(package: &str, path: &str) -> Option<()> {
    if !portable_java_component(package)
        || !package.split('.').all(|part| {
            part.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
    {
        return None;
    }
    let relative = if let Some(rest) = path.strip_prefix("/data/data/") {
        rest.strip_prefix(package)?.strip_prefix('/')?
    } else if let Some(rest) = path.strip_prefix("/data/Android/data/") {
        rest.strip_prefix(package)?.strip_prefix('/')?
    } else {
        return None;
    };
    let mut components = relative.split('/');
    let first = components.next()?;
    let first_lower = first.to_ascii_lowercase();
    if !portable_java_component(first)
        || protected_component(first)
        || first_lower == "shared_prefs"
    {
        return None;
    }
    let mut has_child = false;
    for part in components {
        has_child = true;
        if !portable_java_component(part) || protected_component(part) {
            return None;
        }
    }
    if !has_child
        && (matches!(
            first_lower.as_str(),
            "files" | "cache" | "no_backup" | "code_cache" | "databases"
        ) || first_lower.starts_with("app_"))
    {
        return None;
    }
    Some(())
}

fn parent<'a>(loc: &Location<'a>, create: bool) -> io::Result<(Dir, &'a str)> {
    let (folder, name) = loc.path.rsplit_once('/').unwrap_or((".", loc.path));
    if !portable_java_component(name) {
        return Err(denied());
    }
    Ok((open_private_chain(&loc.mount.dir, folder, create)?, name))
}

fn ordinary(meta: &cap_std::fs::Metadata) -> bool {
    !meta.is_symlink() && (meta.is_file() || meta.is_dir())
}

impl Files {
    fn private_java_location<'a>(
        &'a self,
        package: &str,
        path: &'a str,
    ) -> io::Result<Location<'a>> {
        if path.len() > self.max_path as usize || private_relative(package, path).is_none() {
            return Err(denied());
        }
        let loc = self.location(path).map_err(|_| denied())?;
        if loc.mount.prefix != "/data" || !loc.mount.writable || loc.path == "." {
            return Err(denied());
        }
        Ok(loc)
    }

    pub(crate) fn java_file_mutation(
        &self,
        op: JavaFileMutation,
        package: &str,
        path: &str,
        destination: Option<&str>,
    ) -> io::Result<bool> {
        use JavaFileMutation::*;
        let src = self.private_java_location(package, path)?;
        let (dir, name) = parent(&src, matches!(op, Mkdirs))?;
        match op {
            Mkdir | Mkdirs => match dir.create_dir_with(name, &private_dir_builder()) {
                Ok(()) => Ok(true),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
                Err(e) => Err(e),
            },
            CreateNew => {
                // CREATE_NEW protects the existing name atomically, even if
                // it is a symlink. Never truncate an existing game file.
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use cap_std::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                match dir.open_with(name, &options) {
                    Ok(_) => Ok(true),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
                    Err(e) => Err(e),
                }
            }
            Delete => {
                let meta = dir.symlink_metadata(name)?;
                if !ordinary(&meta) {
                    return Err(denied());
                }
                if meta.is_dir() {
                    // remove_dir refuses nonempty directories. No recursive
                    // delete and no traversal of links or special files.
                    dir.remove_dir(name)?;
                } else {
                    dir.remove_file(name)?;
                }
                Ok(true)
            }
            Rename => {
                let dst = self.private_java_location(package, destination.ok_or_else(denied)?)?;
                if !std::ptr::eq(src.mount, dst.mount) || !ordinary(&dir.symlink_metadata(name)?) {
                    return Err(denied());
                }
                let (target_dir, target) = parent(&dst, false)?;
                match target_dir.symlink_metadata(target) {
                    Ok(meta) if !ordinary(&meta) => return Err(denied()),
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
                // Same granted mount, using capabilities for both sides.
                // The underlying host reports whether its atomic rename
                // succeeds; no delete-then-copy fallback is used.
                dir.rename(name, &target_dir, target)?;
                Ok(true)
            }
        }
    }
}
