//! `games/<id>.profile`: flat `key = value` lines, `#` starts a comment.
//! docs/ADDING-GAMES.md describes the keys; the game host reads the same file.
use crate::{Context, Result};
use std::path::{Component, Path, PathBuf};

#[derive(Debug)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub package: Option<String>,
    pub payload: PathBuf,
    pub data: PathBuf,
    /// Payload-relative path of the library the game starts from.
    pub root_library: String,
    pub timeout: u64,
    /// A host program of its own, and the arguments it takes.
    pub program: Option<String>,
    pub arguments: Option<String>,
    /// Payload archives to rewrite without compression.
    pub repack: Vec<String>,
    pub extract: Vec<Extract>,
}

/// `import_extract = <payload zip>|<entry>|<data file>`
#[derive(Debug)]
pub struct Extract {
    pub archive: String,
    pub entry: String,
    pub output: String,
}

/// The user's folder for application data, `{localappdata}` in a profile.
fn application_data() -> Result<PathBuf> {
    let variable = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    if cfg!(windows) {
        variable("LOCALAPPDATA").map(PathBuf::from)
    } else {
        variable("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(variable("HOME")?).join(".local/share")))
    }
    .ok_or_else(|| "The user's data folder is unknown".into())
}

/// Replaces the placeholders that name folders.
pub fn expand(root: &Path, value: &str) -> Result<String> {
    let mut value = value.replace("{repo}", &root.to_string_lossy());
    if value.contains("{localappdata}") {
        value = value.replace("{localappdata}", &application_data()?.to_string_lossy());
    }
    Ok(value)
}

/// A relative path that stays inside the folder it is joined to.
pub fn contained(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    // A colon would name a drive or an NTFS stream.
    if name.contains('\0') || (cfg!(windows) && name.contains(':')) {
        return None;
    }
    let mut path = PathBuf::new();
    for component in Path::new(&name).components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

impl Profile {
    pub fn load(root: &Path, id: &str) -> Result<Self> {
        let path = root.join("games").join(format!("{id}.profile"));
        let text = std::fs::read_to_string(&path).context(path.display())?;
        Self::parse(root, id, &text).map_err(|error| format!("games/{id}.profile: {error}"))
    }
    pub fn parse(root: &Path, id: &str, text: &str) -> Result<Self> {
        let fields: Vec<(&str, &str)> = text
            .trim_start_matches('\u{feff}') // Notepad's byte order mark
            .lines()
            .filter_map(|line| line.split('#').next()?.split_once('='))
            .map(|(key, value)| (key.trim(), value.trim()))
            .filter(|(_, value)| !value.is_empty())
            .collect();
        let all = |key: &'static str| fields.iter().filter(move |f| f.0 == key).map(|f| f.1);
        let first = |key| all(key).next();
        let need = |key| first(key).ok_or_else(|| format!("{key} is missing"));
        let folder = |key| -> Result<PathBuf> { Ok(root.join(expand(root, need(key)?)?)) };
        let extract = |value: &str| {
            let parts: Vec<_> = value.split('|').map(str::trim).collect();
            let [archive, entry, output] = parts[..] else {
                return Err(format!(
                    "import_extract must be <payload zip>|<entry>|<data file>: {value}"
                ));
            };
            Ok(Extract {
                archive: archive.into(),
                entry: entry.into(),
                output: output.into(),
            })
        };
        Ok(Self {
            id: id.into(),
            name: first("name").unwrap_or(id).into(),
            description: first("desc").unwrap_or_default().into(),
            package: first("package_name").map(String::from),
            payload: folder("payload_dir")?,
            data: folder("data_dir")?,
            root_library: need("root_lib")?.into(),
            timeout: match first("render_timeout") {
                None => 600,
                Some(text) => text
                    .parse()
                    .map_err(|_| format!("render_timeout is not a number: {text}"))?,
            },
            program: first("exe").map(String::from),
            arguments: first("args").map(String::from),
            repack: all("import_repack_stored").map(String::from).collect(),
            extract: all("import_extract").map(extract).collect::<Result<_>>()?,
        })
    }
    pub fn imported(&self) -> bool {
        self.payload.join(&self.root_library).is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fields_and_rejects_bad_ones() {
        let root = Path::new("/armr");
        let text = "\u{feff}name = A Game # note\npayload_dir = apps/a/payload\n\
                    data_dir={repo}/x\nroot_lib = lib/arm64-v8a/liba.so\n\
                    import_extract = a.obb | b/c.rsb | c.raw\nunknown = 1\n";
        let profile = Profile::parse(root, "a", text).unwrap();
        assert_eq!(profile.name, "A Game");
        assert_eq!(profile.payload, root.join("apps/a/payload"));
        assert_eq!(profile.data, root.join("x"));
        assert_eq!(profile.timeout, 600);
        assert_eq!(profile.extract[0].entry, "b/c.rsb");
        for bad in ["import_extract = a|b", "render_timeout = soon"] {
            assert!(Profile::parse(root, "a", &format!("{text}{bad}\n")).is_err());
        }
        assert!(Profile::parse(root, "a", "name = x").is_err());
    }
    #[test]
    fn contained_paths() {
        assert_eq!(contained("a/./b"), Some(PathBuf::from("a/b")));
        assert_eq!(contained("a\\b"), Some(PathBuf::from("a/b")));
        for bad in ["../a", "a/../../b", "/etc/x", "\\x", "", "."] {
            assert_eq!(contained(bad), None, "{bad}");
        }
    }
    /// Every profile in the repository must load.
    #[test]
    fn repository_profiles() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        if std::env::var_os(if cfg!(windows) {
            "LOCALAPPDATA"
        } else {
            "HOME"
        })
        .is_none()
        {
            return;
        }
        let library = crate::Library::at(&root);
        let ids = library.ids().unwrap();
        assert!(ids.len() >= 3);
        for id in ids {
            library.profile(&id).unwrap();
        }
    }
}
