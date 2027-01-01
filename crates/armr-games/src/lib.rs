//! The game library behind the `armr` command: what the profiles in `games/`
//! describe, staging packages, and starting and stopping the game host. The
//! same code runs on Linux and Windows.
#![forbid(unsafe_code)]
mod import;
mod profile;
mod run;
mod session_log;

pub use import::import;
pub use profile::Profile;
pub use run::{
    prepare_launch, run, split_arguments, status, stop, GuiPoll, GuiSession, LaunchSpec, Status,
};
pub use session_log::SessionLine;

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
        armr_package::find_library_root()
            .map(Self::at)
            .map_err(|e| e.to_string())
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

/// Quick read-only rejection before staging or deletion. A caller must still
/// acquire the path leases before changing anything, closing the check/use gap.
fn ensure_inactive(library: &Library, profile: &Profile) -> Result<()> {
    match status(library, profile)? {
        Status::Running(pid) => Err(format!(
            "{} is running (process {pid}). Stop it first: armr stop {}",
            profile.name, profile.id
        )),
        Status::InUse => Err("Game files are in use by another launcher; close it first.".into()),
        _ => Ok(()),
    }
}

/// Serialize read-only access to an imported managed app's `base.apk`. The
/// callback runs while the payload/save lease is held, so the caller must not
/// acquire the same lease again. Admission of the APK for a particular engine
/// remains with the callback; this helper never accepts an arbitrary path.
fn with_installed_managed<T>(
    library: &Library,
    id: &str,
    expected_driver: armr_package::GameDriver,
    work: impl FnOnce(&Path, &str) -> Result<T>,
) -> Result<T> {
    let profile = library.profile(id)?;
    if profile.driver != expected_driver {
        return Err(
            if expected_driver == armr_package::GameDriver::ManagedPilot {
                "Not a managed_pilot profile".into()
            } else {
                "Not a managed_mixed_pilot profile".into()
            },
        );
    }
    ensure_inactive(library, &profile)?;
    if !profile.imported() {
        return Err(format!("{} is not imported", profile.name));
    }
    let package = profile
        .package
        .as_deref()
        .ok_or("Managed app profile has no package")?;
    let base = profile.payload.join("base.apk");
    let _lease = armr_platform::game_lease::GameLease::acquire(&profile.payload, &profile.data)
        .context("Cannot reserve managed app files")?;
    work(&base, package)
}

/// Run a named, explicitly trusted, bounded managed APK under the same payload
/// and save lease as imports. No PID records, binaries or custom profile
/// commands are involved. Validate the pinned manifest on each launch.
pub fn with_owned_managed<T>(
    library: &Library,
    id: &str,
    work: impl FnOnce(armr_package::ManagedProgram) -> Result<T>,
) -> Result<T> {
    with_installed_managed(
        library,
        id,
        armr_package::GameDriver::ManagedPilot,
        |base, package| {
            let program = armr_package::owned_managed_activity_for_package(base, Some(package))
                .context("Managed app launch admission")?;
            work(program)
        },
    )
}

/// Run an imported mixed managed/native APK under the same payload and save
/// lease as imports. The callback runs while that lease is held. The profile
/// must use the mixed managed driver, and the APK must match the profile's
/// package identity. Admission auto-discovers one exact JNI root and its
/// bounded canonical ARM64 catalog from the same opened APK; callers cannot
/// supply a library path or logical library name.
pub fn with_owned_mixed<T>(
    library: &Library,
    id: &str,
    work: impl FnOnce(armr_package::OwnedMixedActivity) -> Result<T>,
) -> Result<T> {
    with_installed_managed(
        library,
        id,
        armr_package::GameDriver::ManagedMixedPilot,
        |base, package| {
            let activity = armr_package::owned_mixed_activity_auto_for_package(base, Some(package))
                .context("Mixed app launch admission")?;
            work(activity)
        },
    )
}

/// Deletes an imported game. Save data stays unless `saves` is set.
pub fn remove(library: &Library, id: &str, saves: bool) -> Result<()> {
    let profile = library.profile(id)?;
    crate::ensure_inactive(library, &profile)?;
    let mut folders = vec![(&profile.payload, "game files")];
    if saves {
        folders.push((&profile.data, "save data"));
    }
    // Validate *every* existing target before creating any marker or removing
    // the payload. An invalid save path must not turn this into a partial delete.
    if !folders.iter().any(|(path, _)| path.exists()) {
        println!("{} is not imported.", profile.name);
        return Ok(());
    }
    for (folder, _) in &folders {
        if folder.exists() {
            check_managed_folder(library, folder)?;
        }
    }
    let _lease = armr_platform::game_lease::GameLease::acquire(&profile.payload, &profile.data)
        .context("Cannot safely remove game files")?;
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
