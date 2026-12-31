//! Preferences use only the configured guest-data directory capability.
//! No ambient path lookup or host account storage is used by framework code.
use super::*;

impl Files {
    pub(crate) fn java_preferences_dir(&self, package: &str, create: bool) -> io::Result<Dir> {
        let invalid = || io::Error::from(io::ErrorKind::PermissionDenied);
        if package.is_empty()
            || package.contains(['/', '\\', ':', '\0'])
            || package.split('.').any(|p| p.is_empty())
        {
            return Err(invalid());
        }
        let path = format!("/data/data/{package}/shared_prefs");
        let loc = self.location(&path).map_err(|error| {
            io::Error::from(if error == 2 {
                io::ErrorKind::NotFound
            } else {
                io::ErrorKind::PermissionDenied
            })
        })?;
        // The launcher explicitly grants /data for its own game. Do not use
        // an unrelated root mount, nor create data in an APK payload mount.
        if loc.mount.prefix != "/data" || (create && !loc.mount.writable) {
            return Err(invalid());
        }
        if create {
            loc.mount.dir.create_dir_all(loc.path)?;
        }
        loc.mount.dir.open_dir(loc.path)
    }
}
