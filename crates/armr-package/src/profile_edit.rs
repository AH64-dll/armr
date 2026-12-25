//! Copy-on-write legacy launch profile editing; no runtime/command execution.
//! The caller supplies a trusted local source and explicit fresh destination.
//! This is not a same-user adversarial filesystem sandbox.
use crate::{profile::relative_path_safe, GameProfile};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const MAX: u64 = 256 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);
fn invalid(msg: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, msg)
}
fn check_metadata(path: &Path, directory: bool) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    if (directory && !m.is_dir()) || (!directory && !m.is_file()) {
        return Err(invalid("expected ordinary directory/file"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(invalid("reparse point not admitted"));
        }
    }
    Ok(())
}
fn read_source(path: &Path) -> Result<String> {
    check_metadata(path, false)?;
    let mut content = String::new();
    File::open(path)?
        .take(MAX + 1)
        .read_to_string(&mut content)?;
    if content.len() as u64 > MAX {
        return Err(invalid("profile exceeds size limit"));
    }
    GameProfile::parse(&content)?;
    Ok(content)
}
fn line_key(line: &str) -> Option<&str> {
    line.split('#')
        .next()?
        .split_once('=')
        .map(|(key, _)| key.trim())
}
fn edit(content: &str, key: &str, value: &str) -> Result<String> {
    if value.len() > 4096 || value.chars().any(|c| c.is_control() || c == '#') {
        return Err(invalid("invalid profile value"));
    }
    let value = value.trim();
    match key {
        "name" if !value.is_empty() => {}
        "desc" => {}
        "render_timeout" if value.parse::<u64>().is_ok_and(|n| (1..=86400).contains(&n)) => {}
        "host_inflate" if matches!(value, "true" | "false") => {}
        _ => return Err(invalid("unsupported launcher field or invalid value")),
    }
    // Keep a leading UTF-8 BOM, but do not let it hide the first field.
    let (bom, content) = match content.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", content),
    };
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    // The legacy parser selects the last matching field. Retain all unknown
    // fields, earlier duplicates, non-target comments and line-ending bytes.
    let selected = lines.iter().rposition(|line| line_key(line) == Some(key));
    let mut out = String::with_capacity(content.len().min(MAX as usize) + value.len() + 32);
    out.push_str(bom);
    for (i, line) in lines.into_iter().enumerate() {
        if Some(i) != selected {
            out.push_str(line);
            continue;
        }
        let (body, ending) = if let Some(body) = line.strip_suffix("\r\n") {
            (body, "\r\n")
        } else if let Some(body) = line.strip_suffix('\n') {
            (body, "\n")
        } else {
            (line, "")
        };
        out.push_str(key);
        out.push_str(" = ");
        out.push_str(value);
        if let Some((_, comment)) = body.split_once('#') {
            out.push_str(" #");
            out.push_str(comment);
        }
        out.push_str(ending);
    }
    if selected.is_none() {
        let newline = if content.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.push_str(key);
        out.push_str(" = ");
        out.push_str(value);
        out.push_str(newline);
    }
    if out.len() as u64 > MAX {
        return Err(invalid("edited profile exceeds size limit"));
    }
    GameProfile::parse(&out)?;
    Ok(out)
}
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
/// Publish a new edited copy under an explicit trusted parent. Never overwrite
/// or modify source or destination. An exclusive sibling and hard-link provide
/// no-clobber publication of fully written bytes; filesystems without hard-link
/// support refuse rather than substituting a potentially destructive rename.
pub fn copy_edit_profile(
    source: &Path,
    destination: &Path,
    key: &str,
    value: &str,
) -> Result<GameProfile> {
    let name = destination
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("destination must have a UTF-8 filename"))?;
    if destination.extension().and_then(|s| s.to_str()) != Some("profile")
        || !relative_path_safe(name)
    {
        return Err(invalid("destination must be an ordinary .profile filename"));
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    check_metadata(parent, true)?;
    let content = edit(&read_source(source)?, key, value)?;
    let verified = GameProfile::parse(&content)?;
    let mut selected = None;
    for _ in 0..64 {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(".armr-profile-{}-{n}.tmp", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&temp) {
            Ok(file) => {
                selected = Some((Temporary(temp), file));
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err.into()),
        }
    }
    let (temp, mut file) = selected.ok_or_else(|| invalid("could not create private sibling"))?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::hard_link(&temp.0, destination)?;
    Ok(verified)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &str = include_str!("../../../games/ctr.profile");
    #[test]
    fn only_effective_field_edited_and_metadata_preserved() {
        // Windows checkout may already use CRLF for include_str! bytes.
        // Construct the same exact CRLF fixture from either checkout form.
        let source_lf = SOURCE.replace("\r\n", "\n");
        let content = format!(
            "{}\r\nname = final # keep this\r\ncustom = alpha=beta\r\n",
            source_lf.replace('\n', "\r\n")
        );
        assert!(!content.contains("\r\r\n"));
        let edited = edit(&content, "name", "واجهة 🐋").unwrap();
        assert!(edited.contains("name = Cut the Rope\r\n"));
        assert!(edited.contains("name = واجهة 🐋 # keep this\r\ncustom = alpha=beta\r\n"));
        let profile = GameProfile::parse(&edited).unwrap();
        assert_eq!(profile.name, "واجهة 🐋");
        assert_eq!(profile.additional["custom"], "alpha=beta");
        assert_eq!(
            profile.package_name,
            GameProfile::parse(SOURCE).unwrap().package_name
        );
    }
    #[test]
    fn missing_field_and_refusal_bounds() {
        let content = SOURCE
            .lines()
            .filter(|s| !s.starts_with("desc"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(edit(&content, "desc", "new description")
            .unwrap()
            .ends_with("\ndesc = new description\n"));
        for (key, val) in [
            ("root_lib", "foo.so"),
            ("name", ""),
            ("name", "bad\nroot_lib=changed"),
            ("desc", "bad#comment"),
            ("render_timeout", "0"),
            ("render_timeout", "86401"),
            ("host_inflate", "maybe"),
        ] {
            assert!(edit(SOURCE, key, val).is_err(), "{key}={val}");
        }
    }
    #[test]
    fn actual_copy_no_clobber() {
        let root = std::env::temp_dir().join(format!(
            "armr-profile-edit-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        struct Dir(PathBuf);
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Dir(root.clone());
        let source = root.join("source.profile");
        let destination = root.join("copy.profile");
        fs::write(&source, SOURCE).unwrap();
        let edited = copy_edit_profile(&source, &destination, "render_timeout", "42").unwrap();
        assert_eq!(edited.render_timeout, 42);
        assert_eq!(fs::read_to_string(&source).unwrap(), SOURCE);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&destination).unwrap().permissions().mode() & 0o077,
                0
            );
        }
        let copy = fs::read(&destination).unwrap();
        assert!(copy_edit_profile(&source, &destination, "name", "wrong overwrite").is_err());
        assert!(copy_edit_profile(&source, &source, "name", "wrong overwrite").is_err());
        assert_eq!(fs::read(&destination).unwrap(), copy);
        assert_eq!(fs::read_to_string(&source).unwrap(), SOURCE);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&source, root.join("link.profile")).unwrap();
            assert!(copy_edit_profile(&source, &root.join("link.profile"), "name", "bad").is_err());
            assert!(copy_edit_profile(
                &root.join("link.profile"),
                &root.join("other.profile"),
                "name",
                "bad"
            )
            .is_err());
        }
    }
    #[test]
    fn utf8_bom_is_kept_and_first_field_still_matches() {
        let content = "\u{feff}name = Old\npayload_dir=a\ndata_dir=b\nroot_lib=c\npackage_name=d\n";
        let edited = edit(content, "name", "New").unwrap();
        assert!(edited.starts_with("\u{feff}name = New\n"));
        assert_eq!(edited.matches("name = ").count(), 1);
        assert_eq!(GameProfile::parse(&edited).unwrap().name, "New");
    }
}
