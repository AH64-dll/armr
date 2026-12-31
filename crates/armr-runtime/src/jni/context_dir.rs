//! Context private/external directories are backed by the launcher's existing
//! /data capability. Internal directories must exist under a write-enabled mount;
//! optional external storage returns null when unavailable. No host path is
//! published to the guest; no backup/cache eviction service is implied.
use super::{
    dispatch::{Call, Reply},
    reference::normalize,
};
use armr_jni::text::JavaString;

/// Only known Android framework subclasses. Do not infer application-defined
/// inheritance merely from a class name that happens to end with Activity.
pub(super) fn is_context(ty: &str) -> bool {
    matches!(
        normalize(ty),
        "android/content/Context"
            | "android/content/ContextWrapper"
            | "android/view/ContextThemeWrapper"
            | "android/app/Activity"
            | "android/app/NativeActivity"
            | "android/app/Application"
            | "android/app/Service"
    )
}

#[derive(Default)]
pub(super) struct Package(Option<String>);

impl Package {
    pub(super) fn name(&self) -> Option<&str> {
        self.0.as_deref()
    }
    pub(super) fn configure(&mut self, name: &[u8]) -> bool {
        if name.is_empty() {
            self.0 = None;
            return true;
        }
        // Keep unsafe path components out of package-scoped directories. An
        // invalid update does not replace a previously valid launch identity.
        if name.len() > 1024
            || !name.split(|&c| c == b'.').all(|part| {
                part.first().is_some_and(u8::is_ascii_alphabetic)
                    && part
                        .iter()
                        .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            })
        {
            return false;
        }
        self.0 = std::str::from_utf8(name).ok().map(str::to_owned);
        self.0.is_some()
    }
}

#[derive(Clone, Copy)]
pub(super) enum Dir {
    Data,
    Files,
    Cache,
    NoBackup,
    CodeCache,
    ExternalFiles,
    ExternalCache,
    Custom,
    Database,
}

/// JNI strings use modified UTF-8. Host filenames need real Unicode scalar
/// paths, not lossy decoding or unpaired UTF-16 surrogates.
pub(super) fn native_text(raw: &[u8]) -> Option<String> {
    JavaString::from_storage(raw)
        .ok()
        .and_then(|text| String::from_utf16(text.units()).ok())
}

/// Restrict caller-chosen names to portable relative components. In particular
/// avoid Windows aliases, separators, ADS syntax, and traversal.
fn safe_component(raw: &[u8]) -> bool {
    raw.len() <= 255
        && native_text(raw).is_some_and(|name| crate::files::portable_java_component(&name))
}

impl Dir {
    pub(super) fn lookup(name: &str, sig: &str) -> Option<Self> {
        Some(match (name, sig) {
            ("getDataDir", "()Ljava/io/File;") => Self::Data,
            ("getFilesDir", "()Ljava/io/File;") => Self::Files,
            ("getCacheDir", "()Ljava/io/File;") => Self::Cache,
            ("getNoBackupFilesDir", "()Ljava/io/File;") => Self::NoBackup,
            ("getCodeCacheDir", "()Ljava/io/File;") => Self::CodeCache,
            ("getExternalCacheDir", "()Ljava/io/File;") => Self::ExternalCache,
            ("getExternalFilesDir", "(Ljava/lang/String;)Ljava/io/File;") => Self::ExternalFiles,
            ("getDir", "(Ljava/lang/String;I)Ljava/io/File;") => Self::Custom,
            ("getDatabasePath", "(Ljava/lang/String;)Ljava/io/File;") => Self::Database,
            _ => return None,
        })
    }
    fn external(self) -> bool {
        matches!(self, Self::ExternalFiles | Self::ExternalCache)
    }
    fn path(self, package: &Package, ty: &[u8]) -> Option<Vec<u8>> {
        let package = package.name()?;
        let root = if self.external() {
            "/data/Android/data/"
        } else {
            "/data/data/"
        };
        let leaf = match self {
            Self::Data => "",
            Self::Files | Self::ExternalFiles => "/files",
            Self::Cache | Self::ExternalCache => "/cache",
            Self::NoBackup => "/no_backup",
            Self::CodeCache => "/code_cache",
            Self::Custom => "/app_",
            Self::Database => "/databases/",
        };
        let mut path = format!("{root}{package}{leaf}").into_bytes();
        if matches!(self, Self::ExternalFiles) && !ty.is_empty() {
            if ty.len() > 4096 || !ty.split(|&c| c == b'/').all(safe_component) {
                return None;
            }
            path.push(b'/');
            path.extend_from_slice(ty);
        }
        if matches!(self, Self::Custom | Self::Database) {
            if !safe_component(ty) {
                return None;
            }
            path.extend_from_slice(ty);
        }
        Some(path)
    }
}

pub(super) fn invoke(
    call: &Call<'_>,
    dir: Dir,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Result<Reply, &'static str> {
    let receiver = call.object(call.receiver)?;
    let ty =
        std::str::from_utf8(&receiver.payload.name).map_err(|_| "invalid Context receiver type")?;
    if !is_context(ty) {
        return Err("invalid Context directory receiver");
    }
    let mut name = &[][..];
    if matches!(dir, Dir::ExternalFiles | Dir::Custom | Dir::Database) {
        let handle = arg(0)?;
        if handle != 0 {
            name = call.string(handle)?;
        } else if !dir.external() {
            return Ok(Reply::Throw(
                "java/lang/NullPointerException",
                "directory or database name is null",
            ));
        }
        if matches!(dir, Dir::Custom) && arg(1)? as u32 != 0 {
            return Ok(Reply::Throw(
                "java/lang/IllegalArgumentException",
                "only private directory mode is supported",
            ));
        }
    }
    let unavailable = || {
        if dir.external() {
            Reply::Bits(0)
        } else {
            Reply::Throw(
                "java/lang/IllegalStateException",
                "guest private data storage unavailable",
            )
        }
    };
    if call.store.package.name().is_none() {
        return Ok(unavailable());
    }
    let Some(path) = dir.path(&call.store.package, name) else {
        return Ok(if dir.external() {
            Reply::Bits(0)
        } else {
            Reply::Throw(
                "java/lang/IllegalArgumentException",
                "invalid relative directory or database name",
            )
        });
    };
    // getDatabasePath returns a File for the name, not a newly created empty
    // database. Only its private parent directory is guaranteed.
    let parent = if matches!(dir, Dir::Database) {
        path.iter().rposition(|&b| b == b'/').map(|at| &path[..at])
    } else {
        Some(path.as_slice())
    };
    let ready = call
        .files
        .zip(parent.and_then(native_text))
        .is_some_and(|(files, folder)| files.ensure_java_data_directory(&folder));
    Ok(if ready {
        Reply::Object("Ljava/io/File;", path)
    } else {
        unavailable()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_framework_contexts_can_serve_directories() {
        assert!(is_context("Landroid/app/NativeActivity;"));
        assert!(is_context("android/app/Service"));
        assert!(is_context("android/content/ContextWrapper"));
        assert!(!is_context("app/FakeActivity"));
        assert!(!is_context("java/io/File"));
    }

    #[test]
    fn launches_keep_distinct_contexts_and_never_publish_host_paths() {
        let mut a = Package::default();
        let mut b = Package::default();
        assert!(Dir::Files.path(&a, b"").is_none());
        assert!(a.configure(b"dev.armr.test_2"));
        assert!(b.configure(b"org.other"));
        for bad in [
            &b"../oops"[..],
            b"dev..armr",
            b"2illegal",
            b"bad/dir",
            b"a\\b",
            b"a:b",
            b"a\0b",
        ] {
            assert!(!a.configure(bad));
        }
        assert_eq!(
            Dir::Data.path(&a, b"").unwrap(),
            b"/data/data/dev.armr.test_2"
        );
        assert_eq!(
            Dir::NoBackup.path(&a, b"").unwrap(),
            b"/data/data/dev.armr.test_2/no_backup"
        );
        assert_eq!(
            Dir::CodeCache.path(&a, b"").unwrap(),
            b"/data/data/dev.armr.test_2/code_cache"
        );
        assert_eq!(
            Dir::Custom.path(&a, b"custom").unwrap(),
            b"/data/data/dev.armr.test_2/app_custom"
        );
        assert_eq!(
            Dir::Database.path(&a, b"test.db").unwrap(),
            b"/data/data/dev.armr.test_2/databases/test.db"
        );
        for bad in [
            &b"../other"[..],
            b"nested/file",
            b"con",
            b"NUL.txt",
            b"file. ",
            b"bad\\path",
            b"bad:stream",
            b"\xed\xa0\x80",
        ] {
            assert!(Dir::Database.path(&a, bad).is_none());
            assert!(Dir::Custom.path(&a, bad).is_none());
        }
        assert_eq!(
            Dir::Files.path(&a, b"").unwrap(),
            b"/data/data/dev.armr.test_2/files"
        );
        assert_eq!(
            Dir::Cache.path(&a, b"").unwrap(),
            b"/data/data/dev.armr.test_2/cache"
        );
        assert_eq!(
            Dir::ExternalCache.path(&a, b"").unwrap(),
            b"/data/Android/data/dev.armr.test_2/cache"
        );
        assert_eq!(
            Dir::ExternalFiles.path(&b, b"").unwrap(),
            b"/data/Android/data/org.other/files"
        );
        assert_eq!(
            Dir::ExternalFiles.path(&b, b"Pictures/Art").unwrap(),
            b"/data/Android/data/org.other/files/Pictures/Art"
        );
        for ty in [
            &b"../x"[..],
            b"/Pictures",
            b"x//y",
            b"x/./y",
            b"x\\y",
            b"C:cf",
            b"x\xc0\x80y",
        ] {
            assert!(Dir::ExternalFiles.path(&a, ty).is_none());
        }
        assert!(a.configure(b""));
        assert!(Dir::Files.path(&a, b"").is_none());
        assert!(Dir::ExternalFiles.path(&b, b"Downloads").is_some());
        assert!(Dir::lookup("getObbDirs", "()[Ljava/io/File;").is_none());
    }
}
