use armr_types::{ArmrError, ErrorKind, Result};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const MAX_PROFILE: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum GameDriver {
    Unity,
    Pvz,
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct GameProfile {
    pub id: String,
    pub name: String,
    pub driver: GameDriver,
    pub payload_dir: String,
    pub data_dir: String,
    pub root_lib: String,
    pub package_name: String,
    pub package_version: String,
    pub package_code_path: String,
    pub exe: String,
    pub script: String,
    pub description: String,
    pub host_inflate: bool,
    pub render_timeout: u64,
    /// Preserve optional launcher/import fields, including unknown future fields.
    /// They are metadata; this parser never executes any command template.
    pub additional: BTreeMap<String, String>,
}
fn invalid(message: impl Into<String>) -> ArmrError {
    ArmrError::new(ErrorKind::InvalidInput, message)
}
pub fn relative_path_safe(path: &str) -> bool {
    // Check both OS separators even on Unix; reject ADS, device and drive names.
    if path.is_empty()
        || path.starts_with(['/', '\\'])
        || path.chars().any(|c| c.is_control() || c == ':')
    {
        return false;
    }
    path.split(['/', '\\']).all(|x| {
        if x.is_empty()
            || matches!(x, "." | "..")
            || x.ends_with(['.', ' '])
            || x.contains(['<', '>', '"', '|', '?', '*'])
        {
            return false;
        }
        let stem = x.split('.').next().unwrap_or("").to_ascii_uppercase();
        let numbered = |prefix: &str| {
            stem.strip_prefix(prefix)
                .is_some_and(|v| v.len() == 1 && matches!(v.as_bytes()[0], b'1'..=b'9'))
        };
        !matches!(
            stem.as_str(),
            "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
        ) && !numbered("COM")
            && !numbered("LPT")
    })
}
/// Resolve an existing path under the explicitly chosen root; canonical path
/// check refuses symlink escapes. Does not create files; caller still must use
/// capability-based handles when opening untrusted paths.
pub fn resolve_inside(root: &Path, relative: &str) -> Result<PathBuf> {
    if !relative_path_safe(relative) {
        return Err(invalid("not a safe relative path"));
    }
    let real_root = fs::canonicalize(root)?;
    let normalized = relative.replace('\\', "/");
    let candidate = fs::canonicalize(real_root.join(normalized))?;
    if !candidate.starts_with(&real_root) {
        return Err(ArmrError::new(
            ErrorKind::PermissionDenied,
            "path outside chosen root",
        ));
    }
    Ok(candidate)
}
impl GameProfile {
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() as u64 > MAX_PROFILE {
            return Err(invalid("profile too large"));
        }
        // Notepad and Windows PowerShell 5 can save UTF-8 with a leading BOM.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut m = BTreeMap::new();
        for (i, line) in text.lines().enumerate() {
            let content = line.split('#').next().unwrap_or("").trim();
            if content.is_empty() {
                continue;
            }
            let (key, value) = content
                .split_once('=')
                .ok_or_else(|| invalid(format!("line {} is not key=value", i + 1)))?;
            let key = key.trim();
            if key.is_empty()
                || key.chars().any(|c| c.is_control())
                || value.chars().any(|c| c == '\0')
            {
                return Err(invalid(format!("line {} invalid field", i + 1)));
            }
            // Legacy parser uses last value; retain behavior.
            m.insert(key.to_owned(), value.trim().to_owned());
        }
        let mut take = |key: &str| m.remove(key).unwrap_or_default();
        let id = take("id");
        let name = take("name");
        let driver = match take("driver").as_str() {
            "" | "unity" => GameDriver::Unity,
            "pvz" => GameDriver::Pvz,
            _ => return Err(invalid("unknown profile driver")),
        };
        let payload_dir = take("payload_dir");
        let data_dir = take("data_dir");
        let root_lib = take("root_lib");
        let package_name = take("package_name");
        if [&payload_dir, &data_dir, &root_lib, &package_name]
            .into_iter()
            .any(String::is_empty)
        {
            return Err(invalid(
                "profile requires payload_dir, data_dir, root_lib, package_name",
            ));
        }
        if !relative_path_safe(&root_lib) {
            return Err(invalid("root library path escapes payload"));
        }
        // Preserve old {localappdata} template without expanding or accessing it here.
        for directory in [&payload_dir, &data_dir] {
            if !relative_path_safe(directory) {
                return Err(invalid("unsafe profile directory"));
            }
        }
        let package_version = take("package_version");
        let code = take("package_code_path");
        let package_code_path = if code.is_empty() { "/app".into() } else { code };
        let exe = take("exe");
        let exe = if exe.is_empty() {
            "ArmrCtrEntryProbe.exe".into()
        } else {
            exe
        };
        if !relative_path_safe(&exe) || exe.contains(['/', '\\']) {
            return Err(invalid("exe must be a filename"));
        }
        let script = take("script");
        if !script.is_empty() && !relative_path_safe(&script) {
            return Err(invalid("unsafe script path"));
        }
        let description = take("desc");
        let host_inflate = matches!(take("host_inflate").as_str(), "1" | "true" | "yes" | "on");
        let timeout = take("render_timeout");
        let render_timeout = if timeout.is_empty() {
            600
        } else {
            timeout
                .parse()
                .map_err(|_| invalid("invalid render_timeout"))?
        };
        Ok(Self {
            id,
            name,
            driver,
            payload_dir,
            data_dir,
            root_lib,
            package_name,
            package_version,
            package_code_path,
            exe,
            script,
            description,
            host_inflate,
            render_timeout,
            additional: m,
        })
    }
}
pub fn load_profile(path: &Path) -> Result<GameProfile> {
    // Restrict read size even when the file changes between metadata and read.
    use std::io::Read;
    let mut text = String::new();
    fs::File::open(path)?
        .take(MAX_PROFILE + 1)
        .read_to_string(&mut text)?;
    GameProfile::parse(&text)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_profiles() {
        for src in [
            include_str!("../../../games/ctr.profile"),
            include_str!("../../../games/pvz1.profile"),
            include_str!("../../../games/candy-crush.profile"),
        ] {
            assert!(GameProfile::parse(src).is_ok(), "{src}");
        }
        let candy = GameProfile::parse(include_str!("../../../games/candy-crush.profile")).unwrap();
        assert!(candy.additional.contains_key("args"));
    }
    #[test]
    fn traversal_and_reserved_names() {
        for bad in [
            "../x",
            "/etc/passwd",
            "C:\\path",
            "foo\\..\\x",
            "nul.txt",
            "com1",
            "dir/a:stream",
            "dir//bad",
            "dir/ok.",
            "a\0",
        ] {
            assert!(!relative_path_safe(bad), "{bad:?}");
        }
        assert!(relative_path_safe("lib/arm64-v8a/libdemo.so"));
    }
    #[test]
    fn reject_malformed() {
        for content in [
            "driver=bad",
            "payload_dir=..\ndata_dir=data\nroot_lib=x\npackage_name=x",
        ] {
            assert!(GameProfile::parse(content).is_err());
        }
    }
    #[test]
    fn utf8_bom_from_windows_editors_is_ignored() {
        let body = "id=qa\npayload_dir=a\ndata_dir=b\nroot_lib=c\npackage_name=d\n";
        let p = GameProfile::parse(&format!("\u{feff}{body}")).unwrap();
        assert_eq!(p.id, "qa");
        assert!(p.additional.is_empty());
        assert!(GameProfile::parse(&format!("\u{feff}# note\n{body}")).is_ok());
    }
}
