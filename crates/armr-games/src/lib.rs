//! The game library behind the `armr` command: what the profiles in `games/`
//! describe, staging packages, and starting and stopping the game host. The
//! same code runs on Linux and Windows.
#![forbid(unsafe_code)]
mod import;
mod profile;
mod run;

pub use import::import;
pub use profile::Profile;
pub use run::{run, status, stop, Status};

use std::fmt::Display;
use std::path::{Path, PathBuf};

/// Errors are messages for the person at the terminal.
pub type Result<T> = std::result::Result<T, String>;

/// Names what failed in front of the system's own message.
trait Context<T> {
    fn context(self, what: impl Display) -> Result<T>;
}
impl<T, E: Display> Context<T> for std::result::Result<T, E> {
    fn context(self, what: impl Display) -> Result<T> {
        self.map_err(|error| format!("{what}: {error}"))
    }
}

/// An ARMR folder: `games/`, the built game host, imported games and logs.
pub struct Library {
    root: PathBuf,
}

impl Library {
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
    /// `ARMR_HOME`, or the nearest folder with game profiles above the
    /// current directory or this program.
    pub fn find() -> Result<Self> {
        if let Some(root) = std::env::var_os("ARMR_HOME").filter(|v| !v.is_empty()) {
            // Host processes run inside the library, not necessarily in the
            // caller's working directory. Anchor this override before resolving
            // profile placeholders or changing a child's working directory.
            return Ok(Self::at(std::path::absolute(root).context("ARMR_HOME")?));
        }
        let program = std::env::current_exe().ok();
        let starts = [std::env::current_dir().ok(), program];
        for start in starts.iter().flatten() {
            for folder in start.ancestors() {
                if Self::at(folder).ids().is_ok_and(|ids| !ids.is_empty()) {
                    return Ok(Self::at(folder));
                }
            }
        }
        Err("No games folder found. Run armr inside the ARMR folder or set ARMR_HOME.".into())
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn ids(&self) -> Result<Vec<String>> {
        let folder = self.root.join("games");
        let mut ids = Vec::new();
        for entry in std::fs::read_dir(&folder).context(folder.display())? {
            let path = entry.context(folder.display())?.path();
            if path.extension().is_some_and(|e| e == "profile") {
                ids.extend(path.file_stem().and_then(|s| s.to_str()).map(String::from));
            }
        }
        ids.sort();
        Ok(ids)
    }
    pub fn profile(&self, id: &str) -> Result<Profile> {
        let ids = self.ids()?;
        if !ids.iter().any(|known| known == id) {
            return Err(format!(
                "There is no game '{id}'. Known games: {}",
                ids.join(", ")
            ));
        }
        Profile::load(&self.root, id)
    }
    /// Where the game host and its libraries were built.
    pub fn build_folder(&self) -> PathBuf {
        match std::env::var_os("ARMR_BUILD_DIR").filter(|v| !v.is_empty()) {
            Some(folder) => folder.into(),
            None if cfg!(windows) => self.root.join(r"native-runtime\win\build\aarch64"),
            None => self.root.join("native-runtime/linux/build"),
        }
    }
    fn runtime_folder(&self) -> PathBuf {
        self.root.join(".runtime")
    }
}

/// Deletes an imported game. Save data stays unless `saves` is set.
pub fn remove(library: &Library, id: &str, saves: bool) -> Result<()> {
    let profile = library.profile(id)?;
    if let Status::Running(process) = status(library, &profile)? {
        return Err(format!(
            "{} is running (process {process}). Stop it first: armr stop {id}",
            profile.name
        ));
    }
    let mut folders = vec![(&profile.payload, "game files")];
    if saves {
        folders.push((&profile.data, "save data"));
    }
    let mut removed = false;
    for (folder, what) in folders {
        if folder.exists() {
            delete_folder(library, folder)?;
            println!("Removed the {what}: {}", folder.display());
            removed = true;
        }
    }
    if !removed {
        println!("{} is not imported.", profile.name);
    } else if !saves && profile.data.exists() {
        println!("Kept the save data: {}", profile.data.display());
    }
    Ok(())
}

/// A profile names the folder, so check that it can't be ARMR itself.
fn check_managed_folder(library: &Library, folder: &Path) -> Result<()> {
    let real = folder.canonicalize().context(folder.display())?;
    let root = library
        .root
        .canonicalize()
        .context(library.root.display())?;
    if root.starts_with(&real) || real.join("games").is_dir() && real.join("crates").is_dir() {
        return Err(format!("Refusing to delete {}", real.display()));
    }
    Ok(())
}

fn delete_folder(library: &Library, folder: &Path) -> Result<()> {
    check_managed_folder(library, folder)?;
    std::fs::remove_dir_all(folder).context(folder.display())
}
