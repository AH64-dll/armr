//! Read-only java.io.File queries for configured guest mounts. A lexical
//! File can exist as a Java object while denoting an unavailable pathname.
use super::file_path::normalize;
use crate::files::Files;
use armr_jni::text::JavaString;
use std::borrow::Cow;

#[derive(Clone, Copy)]
pub(super) enum Query {
    Exists,
    File,
    Directory,
    Length,
}

impl Query {
    pub(super) fn lookup(kind: u32, name: &str, sig: &str) -> Option<Self> {
        Some(match (kind, name, sig) {
            (3, "exists", "()Z") => Self::Exists,
            (3, "isFile", "()Z") => Self::File,
            (3, "isDirectory", "()Z") => Self::Directory,
            (2, "length", "()J") => Self::Length,
            _ => return None,
        })
    }
    pub(super) fn get(self, files: Option<&Files>, value: &[u8]) -> u64 {
        let Some((files, raw)) = files.zip((!value.is_empty()).then_some(value)) else {
            return 0;
        };
        let path = normalize(raw);
        // Most Android paths are plain UTF-8. JNI supplementary characters
        // need their UTF-16 surrogate pairs decoded, not lossy replacement.
        let decoded = match std::str::from_utf8(&path) {
            Ok(s) => Cow::Borrowed(s),
            Err(_) => {
                let Some(s) = JavaString::from_storage(&path)
                    .ok()
                    .and_then(|s| String::from_utf16(s.units()).ok())
                else {
                    return 0;
                };
                Cow::Owned(s)
            }
        };
        let absolute = if decoded.starts_with('/') {
            decoded
        } else {
            let Some(cwd) = files.guest_cwd() else {
                return 0;
            };
            Cow::Owned(format!("{}/{}", cwd.trim_end_matches('/'), decoded))
        };
        let Some(meta) = files.mounted_metadata(&absolute) else {
            return 0;
        };
        match self {
            Self::Exists => 1,
            Self::File => u64::from(meta.is_file()),
            Self::Directory => u64::from(meta.is_dir()),
            // Java leaves the length of a directory unspecified. Report zero,
            // not the size of the host filesystem's directory bookkeeping.
            Self::Length => {
                if meta.is_file() {
                    meta.len()
                } else {
                    0
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn read_only_queries_respect_mounts_and_guest_cwd() {
        let name = format!(
            "armr-file-query-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let tmp = std::env::temp_dir().join(name);
        fs::create_dir(&tmp).unwrap();
        let dir = tmp.join("game");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("shared.dat"), b"hello").unwrap();
        fs::write(dir.join("🟦.dat"), [1; 7]).unwrap();
        fs::write(tmp.join("outside.dat"), [2; 11]).unwrap();
        let mut files = Files::new(32768, 4096);
        files.mount("/app", &dir, false);
        assert!(files.configure("/app"));
        let query = |p: &[u8]| {
            [Query::Exists, Query::File, Query::Directory, Query::Length]
                .map(|q| q.get(Some(&files), p))
        };
        for p in [&b"shared.dat"[..], b"/app/shared.dat", b"/app//shared.dat/"] {
            assert_eq!(query(p), [1, 1, 0, 5]);
        }
        assert_eq!(query(b"/app"), [1, 0, 1, 0]);
        let pairs = JavaString::from_units(&"🟦.dat".encode_utf16().collect::<Vec<_>>())
            .unwrap()
            .modified_utf8();
        assert_eq!(query(&pairs), [1, 1, 0, 7]);
        for path in [
            &b""[..],
            b"/",
            b"missing",
            b"/app/../outside.dat",
            b"../outside.dat",
            b"/app/../game/shared.dat",
            b"xx\xC0\x80.dat",
            b"\xED\xA0\x80",
            b"C:\\host",
            b"/app2/shared.dat",
        ] {
            assert_eq!(query(path), [0; 4]);
        }
        assert_eq!(
            query(tmp.join("outside.dat").to_str().unwrap().as_bytes()),
            [0; 4]
        );
        assert_eq!(Query::Length.get(None, b"/app/shared.dat"), 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink("shared.dat", dir.join("inside-link")).unwrap();
            symlink("../outside.dat", dir.join("outside-link")).unwrap();
            assert_eq!(query(b"inside-link"), [1, 1, 0, 5]);
            assert_eq!(query(b"outside-link"), [0; 4]);
        }
        // Release the directory capability before deleting its mount on Windows.
        drop(files);
        fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn rejects_wrong_method_signatures_before_consulting_filesystem() {
        assert!(Query::lookup(3, "exists", "()Z").is_some());
        assert!(Query::lookup(2, "length", "()J").is_some());
        assert!(Query::lookup(3, "length", "()Z").is_none());
        assert!(Query::lookup(2, "getTotalSpace", "()J").is_none());
        assert!(Query::lookup(4, "isFile", "()Z").is_none());
    }
}
