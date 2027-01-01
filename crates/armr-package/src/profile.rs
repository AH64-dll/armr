use armr_types::{ArmrError, ErrorKind, Result};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub fn valid_render_timeout(seconds: u64) -> bool {
    (1..=86_400).contains(&seconds)
}

pub fn parse_render_timeout(text: &str) -> Option<u64> {
    text.parse().ok().filter(|n| valid_render_timeout(*n))
}

pub(super) const MAX_PROFILE: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum GameDriver {
    Unity,
    Pvz,
    NativeActivity,
    ManagedPilot,
    ManagedMixedPilot,
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct GameProfile {
    pub id: String,
    pub name: String,
    pub driver: GameDriver,
    /// Direct native Activity presentation is host-owner redraw by default.
    /// Worker mode requires actual independent guest EGL presentation.
    pub native_activity_worker_render: bool,
    pub native_activity_guest_owner_render: bool,
    /// Explicit in-process native Activity recreation, never the default.
    pub native_activity_recreate_once: bool,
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
    pub compact_heap: bool,
    pub heap_capacity_mib: u32,
    pub repack: Vec<String>,
    pub extract: Vec<ImportExtract>,
    pub render_timeout: u64,
    /// Preserve optional launcher/import fields, including unknown future fields.
    /// They are metadata; this parser never executes any command template.
    pub additional: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ImportExtract {
    pub archive: String,
    pub entry: String,
    pub output: String,
}

fn relative(value: &str, key: &str) -> Result<String> {
    if !relative_path_safe(value) {
        return Err(invalid(format!("{key} must be a portable relative path")));
    }
    Ok(value.replace('\\', "/"))
}

// Only trusted launch profiles may explicitly select a host-absolute payload or
// data directory. Inspection/copy-edit keeps its original relative-only policy.
fn explicit_host_directory(value: &str) -> bool {
    use std::path::Component;
    let path = Path::new(value);
    path.is_absolute()
        && path.file_name().is_some()
        && path.components().all(|part| match part {
            Component::RootDir => true,
            #[cfg(windows)]
            Component::Prefix(p) => matches!(p.kind(), std::path::Prefix::Disk(_)),
            Component::Normal(s) => s
                .to_str()
                .is_some_and(|s| !s.contains('\\') && relative_path_safe(s)),
            _ => false,
        })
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
        Self::parse_inner(text, None)
    }

    /// Validate the identity of a trusted local launch profile against its
    /// filename. Missing ids inherit the stem; mismatches cannot select a
    /// different script, compat policy or process control file.
    pub fn for_launch(text: &str, id: &str) -> Result<Self> {
        if !relative_path_safe(id) || id.contains(['/', '\\']) {
            return Err(invalid("invalid game profile id"));
        }
        Self::parse_inner(text, Some(id))
    }

    fn parse_inner(text: &str, launch_id: Option<&str>) -> Result<Self> {
        if text.len() as u64 > MAX_PROFILE {
            return Err(invalid("profile too large"));
        }
        // Notepad and Windows PowerShell 5 can save UTF-8 with a leading BOM.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut m = BTreeMap::new();
        let mut repack = Vec::new();
        let mut extract = Vec::new();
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
            let value = value.trim();
            match key {
                "import_repack_stored" => repack.push(relative(value, key)?),
                "import_extract" => {
                    let mut parts = value.split('|').map(str::trim);
                    let mut next = || {
                        parts
                            .next()
                            .ok_or_else(|| invalid("import_extract requires archive|entry|output"))
                            .and_then(|v| relative(v, key))
                    };
                    let rule = ImportExtract {
                        archive: next()?,
                        entry: next()?,
                        output: next()?,
                    };
                    if parts.next().is_some() {
                        return Err(invalid("import_extract requires exactly three paths"));
                    }
                    extract.push(rule);
                }
                _ => {}
            }
            // Last scalar wins; repeated import operations retain file order.
            m.insert(key.to_owned(), value.trim().to_owned());
        }
        let mut take = |key: &str| m.remove(key).unwrap_or_default();
        let mut id = take("id");
        if let Some(stem) = launch_id {
            if !id.is_empty() && id != stem {
                return Err(invalid("profile id does not match filename"));
            }
            id = stem.into();
        }
        let mut name = take("name");
        if name.is_empty() && launch_id.is_some() {
            name = id.clone();
        }
        let driver = match take("driver").as_str() {
            "" | "unity" => GameDriver::Unity,
            "pvz" => GameDriver::Pvz,
            "native_activity" => GameDriver::NativeActivity,
            "managed_pilot" => GameDriver::ManagedPilot,
            "managed_mixed_pilot" => GameDriver::ManagedMixedPilot,
            _ => return Err(invalid("unknown profile driver")),
        };
        let presentation = take("native_activity_presentation");
        if !presentation.is_empty() && driver != GameDriver::NativeActivity {
            return Err(invalid(
                "native_activity_presentation requires native_activity driver",
            ));
        }
        let (native_activity_worker_render, native_activity_guest_owner_render) =
            match presentation.as_str() {
                "" | "owner" => (false, false),
                "worker" => (true, false),
                "guest_owner" => (false, true),
                _ => {
                    return Err(invalid(
                        "native_activity_presentation must be owner, worker or guest_owner",
                    ))
                }
            };
        let recreate = take("native_activity_recreate_once");
        if !recreate.is_empty() && driver != GameDriver::NativeActivity {
            return Err(invalid(
                "native_activity_recreate_once requires native_activity driver",
            ));
        }
        let native_activity_recreate_once = match recreate.as_str() {
            "" | "false" => false,
            "true" => true,
            _ => {
                return Err(invalid(
                    "native_activity_recreate_once must be true or false",
                ))
            }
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
        let root_lib = relative(&root_lib, "root_lib")?;
        // Preserve old {localappdata} template without expanding or accessing it here.
        for directory in [&payload_dir, &data_dir] {
            if !(relative_path_safe(directory)
                || (launch_id.is_some() && explicit_host_directory(directory)))
            {
                return Err(invalid("unsafe profile directory"));
            }
        }
        let package_version = take("package_version");
        let code = take("package_code_path");
        let package_code_path = if code.is_empty() { "/app".into() } else { code };
        let exe = take("exe");
        let exe = if exe.is_empty()
            && matches!(
                driver,
                GameDriver::ManagedPilot | GameDriver::ManagedMixedPilot
            ) {
            "armr.exe".into()
        } else if exe.is_empty() {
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
        let script = script.replace('\\', "/");
        let description = take("desc");
        if matches!(
            driver,
            GameDriver::ManagedPilot | GameDriver::ManagedMixedPilot
        ) && (root_lib != "base.apk"
            || !crate::manifest::valid_package(&package_name)
            || exe != "armr.exe"
            || !script.is_empty()
            || m.get("args").is_some_and(|args| !args.is_empty())
            || !repack.is_empty()
            || !extract.is_empty())
        {
            return Err(invalid("managed_pilot and managed_mixed_pilot require base.apk, a package ID, and the built-in Rust runner without custom arguments or transforms"));
        }
        if driver == GameDriver::NativeActivity {
            let valid_root = root_lib
                .strip_prefix("lib/arm64-v8a/lib")
                .and_then(|name| name.strip_suffix(".so"))
                .is_some_and(crate::manifest::valid_native_library_name);
            if !valid_root || !crate::manifest::valid_package(&package_name) {
                return Err(invalid(
                    "native_activity requires a named ARM64 library and package",
                ));
            }
            if !script.is_empty()
                || !matches!(exe.as_str(), "ArmrCtrEntryProbe.exe" | "ArmrCtrEntryProbe")
                || m.get("args").is_some_and(|args| !args.is_empty())
                || !repack.is_empty()
                || !extract.is_empty()
            {
                return Err(invalid("native_activity requires the standard host without Lua, custom args, or import transforms"));
            }
        }
        let host_inflate = match m.remove("host_inflate").as_deref() {
            Some("1" | "true" | "yes" | "on") => true,
            None | Some("0" | "false" | "no" | "off") => false,
            _ => return Err(invalid("invalid host_inflate boolean")),
        };
        let compact_heap = match m.remove("heap_layout").as_deref() {
            None | Some("legacy") => false,
            Some("compact") => true,
            _ => return Err(invalid("heap_layout must be compact or legacy")),
        };
        let heap_capacity_mib = match m.remove("heap_capacity_mib") {
            None => 32768,
            Some(capacity) => capacity
                .parse::<u32>()
                .ok()
                .filter(|n| (64..=32768).contains(n))
                .ok_or_else(|| invalid("heap_capacity_mib must be 64..32768"))?,
        };
        let render_timeout = match m.remove("render_timeout") {
            None => 600,
            Some(timeout) => parse_render_timeout(&timeout)
                .ok_or_else(|| invalid("render_timeout must be 1..86400 seconds"))?,
        };
        Ok(Self {
            id,
            name,
            driver,
            native_activity_worker_render,
            native_activity_guest_owner_render,
            native_activity_recreate_once,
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
            compact_heap,
            heap_capacity_mib,
            repack,
            extract,
            additional: m,
        })
    }
}
pub fn load_profile(path: &Path) -> Result<GameProfile> {
    GameProfile::parse(&read_profile(path)?)
}

/// Load a bounded manifest for the launcher, importer and native runtime.
pub fn load_launch_profile(path: &Path) -> Result<GameProfile> {
    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("invalid profile filename"))?;
    GameProfile::for_launch(&read_profile(path)?, id)
}

/// Locate the same game library for the CLI and the native game host. An
/// explicit ARMR_HOME always wins, even when a different library is nearer
/// the executable. Never silently fall back when the selected root is invalid.
pub fn find_library_root() -> Result<PathBuf> {
    if let Some(root) = std::env::var_os("ARMR_HOME").filter(|v| !v.is_empty()) {
        let root = std::path::absolute(root)?;
        if !root.join("games").is_dir() {
            return Err(invalid("ARMR_HOME does not contain a games directory"));
        }
        return Ok(root);
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned));
    for start in [std::env::current_dir().ok(), exe_dir]
        .into_iter()
        .flatten()
    {
        for folder in start.ancestors() {
            if fs::read_dir(folder.join("games")).is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    let path = entry.path();
                    path.extension().is_some_and(|v| v == "profile") && path.is_file()
                })
            }) {
                return Ok(folder.to_path_buf());
            }
        }
    }
    Err(invalid(
        "No games folder found. Run armr inside the ARMR folder or set ARMR_HOME.",
    ))
}

fn data_home() -> Result<PathBuf> {
    let env = |key| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    if cfg!(windows) {
        env("LOCALAPPDATA")
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|home| home.join(".local/share")))
    }
    .ok_or_else(|| invalid("no absolute user application-data directory is available"))
}

/// Resolve a directory once. Replace only the leading documented anchor so a
/// literal placeholder in a real host folder name is never expanded twice.
pub fn launch_directory(root: &Path, value: &str) -> Result<PathBuf> {
    if explicit_host_directory(value) {
        return Ok(PathBuf::from(value));
    }
    let path = relative(value, "profile directory")?;
    let (head, tail) = path.split_once('/').unwrap_or((&path, ""));
    match head {
        "{repo}" if tail.is_empty() => Ok(root.to_owned()),
        "{repo}" => Ok(root.join(tail)),
        "{localappdata}" if tail.is_empty() => data_home(),
        "{localappdata}" => Ok(data_home()?.join(tail)),
        _ => Ok(root.join(path)),
    }
}

pub(super) fn read_profile(path: &Path) -> Result<String> {
    use armr_platform::host_files::{open_regular, read_exact_file};
    // Both launcher and inspection/copy-edit require a finite ordinary UTF-8
    // file. A named pipe must not block the launcher, nor can a growing file
    // smuggle additional bytes across the fixed metadata read budget.
    let (file, size) = open_regular(path, MAX_PROFILE)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| invalid("profile allocation failed"))?;
    bytes.resize(size, 0);
    read_exact_file(file, &mut bytes)?;
    String::from_utf8(bytes).map_err(|_| invalid("profile must be UTF-8"))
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
