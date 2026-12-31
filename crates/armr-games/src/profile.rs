//! `games/<id>.profile`: flat `key = value` lines, `#` starts a comment.
//! docs/ADDING-GAMES.md describes the keys; the game host reads the same file.
use crate::{Context, Result};
use armr_package::{launch_directory, load_launch_profile, GameDriver, GameProfile, ImportExtract};
use std::path::{Component, Path, PathBuf};

#[derive(Debug)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub driver: GameDriver,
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
    pub extract: Vec<ImportExtract>,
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
        let profile = load_launch_profile(&path).context(path.display())?;
        Self::from_typed(root, profile)
    }
    pub fn parse(root: &Path, id: &str, text: &str) -> Result<Self> {
        let profile = GameProfile::for_launch(text, id).context(id)?;
        Self::from_typed(root, profile)
    }
    fn from_typed(root: &Path, profile: GameProfile) -> Result<Self> {
        Ok(Self {
            payload: launch_directory(root, &profile.payload_dir).context("payload_dir")?,
            data: launch_directory(root, &profile.data_dir).context("data_dir")?,
            id: profile.id,
            name: profile.name,
            description: profile.description,
            driver: profile.driver,
            package: Some(profile.package_name),
            root_library: profile.root_lib,
            timeout: profile.render_timeout,
            program: Some(profile.exe),
            arguments: profile
                .additional
                .get("args")
                .filter(|s| !s.is_empty())
                .cloned(),
            repack: profile.repack,
            extract: profile.extract,
        })
    }
    pub(crate) fn validate_native_payload(&self, payload: &Path) -> Result<()> {
        if self.driver == GameDriver::NativeActivity {
            armr_package::validate_native_activity_payload(
                payload,
                self.package
                    .as_deref()
                    .ok_or("NativeActivity needs a package")?,
                &self.root_library,
            )
            .context("NativeActivity launch admission")?;
        }
        Ok(())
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
                    package_name=org.armr.fixture\nimport_extract = a.obb | b/c.rsb | c.raw\nunknown = 1\n";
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
