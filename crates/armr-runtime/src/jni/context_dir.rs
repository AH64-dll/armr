//! Context directories follow the ARMR guest storage namespace, never the
//! host filesystem. Returning an abstract File does not create a mount or dir.
use super::{
    dispatch::{Call, Reply},
    reference::normalize,
};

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
    Files,
    Cache,
    ExternalFiles,
    ExternalCache,
}
impl Dir {
    pub(super) fn lookup(name: &str, sig: &str) -> Option<Self> {
        Some(match (name, sig) {
            ("getFilesDir", "()Ljava/io/File;") => Self::Files,
            ("getCacheDir", "()Ljava/io/File;") => Self::Cache,
            ("getExternalCacheDir", "()Ljava/io/File;") => Self::ExternalCache,
            ("getExternalFilesDir", "(Ljava/lang/String;)Ljava/io/File;") => Self::ExternalFiles,
            _ => return None,
        })
    }
    fn path(self, package: &Package, ty: &[u8]) -> Option<Vec<u8>> {
        let package = package.0.as_deref()?;
        let root = match self {
            Self::Files | Self::Cache => "/data/data/",
            Self::ExternalCache | Self::ExternalFiles => "/data/Android/data/",
        };
        let leaf = match self {
            Self::Files | Self::ExternalFiles => "/files",
            Self::Cache | Self::ExternalCache => "/cache",
        };
        let mut path = format!("{root}{package}{leaf}").into_bytes();
        if matches!(self, Self::ExternalFiles) && !ty.is_empty() {
            // Accept portable relative directory names, including standard
            // Android DIRECTORY_* constants. Never broaden mount authority.
            if ty.len() > 4096
                || ty.contains(&0)
                || ty.windows(2).any(|pair| pair == [0xc0, 0x80])
                || ty.contains(&b'\\')
                || ty.contains(&b':')
                || ty
                    .split(|&c| c == b'/')
                    .any(|part| part.is_empty() || part == b"." || part == b"..")
            {
                return None;
            }
            path.push(b'/');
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
    let mut directory = &[][..];
    if matches!(dir, Dir::ExternalFiles) {
        let handle = arg(0)?;
        if handle != 0 {
            directory = call.string(handle)?;
        }
    }
    Ok(dir
        .path(&call.store.package, directory)
        .map_or(Reply::Bits(0), |p| Reply::Object("Ljava/io/File;", p)))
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
