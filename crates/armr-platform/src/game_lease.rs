//! Host-only lifetime guard shared by native game processes and mutating CLI operations.
//! The OS lock, not the existence or contents of a marker, signals ownership.
use fs2::FileExt;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

fn absolute(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.into())
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}
fn canonical_or_new(path: &Path) -> io::Result<PathBuf> {
    let path = absolute(path)?;
    let mut at = path.as_path();
    let mut pending = Vec::new();
    loop {
        match at.canonicalize() {
            Ok(mut full) => {
                for name in pending.into_iter().rev() {
                    full.push(name);
                }
                return Ok(full);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let name = at.file_name().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "missing canonical directory")
                })?;
                // Don't reinterpret a dangling symlink as a new install path.
                if fs::symlink_metadata(at).is_ok() {
                    return Err(e);
                }
                pending.push(name);
                at = at.parent().ok_or(e)?;
            }
            Err(e) => return Err(e),
        }
    }
}
fn marker(full: &Path) -> io::Result<PathBuf> {
    let parent = full.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "filesystem roots cannot be game folders",
        )
    })?;
    let mut name = OsString::from(".");
    name.push(
        full.file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid game folder"))?,
    );
    name.push(".armr-session.lock");
    Ok(parent.join(name))
}
fn busy_err(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::WouldBlock
        || e.raw_os_error() == fs2::lock_contended_error().raw_os_error()
}
fn locks(payload: &Path, data: &Path) -> io::Result<Vec<PathBuf>> {
    let p = canonical_or_new(payload)?;
    let d = canonical_or_new(data)?;
    if p.starts_with(&d) || d.starts_with(&p) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Refusing overlapping game folders: payload and save directories must be separate",
        ));
    }
    let mut paths = vec![marker(&p)?, marker(&d)?];
    paths.sort();
    paths.dedup();
    Ok(paths)
}
fn opened(path: &Path, create: bool) -> io::Result<Option<File>> {
    if create {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        match OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(path)
        {
            Ok(file) => return Ok(Some(file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    let m = match fs::symlink_metadata(path) {
        Err(e) if !create && e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    if !m.is_file() || m.len() != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "unrecognized game lock; leaving {} unchanged",
                path.display()
            ),
        ));
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x00200000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let actual = file.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if actual.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "refusing a reparse-point lock",
            ));
        }
    }
    if !actual.is_file() || actual.len() != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unrecognized lock file; nothing was modified",
        ));
    }
    Ok(Some(file))
}

/// Locks both game paths. Two profiles that share a payload or a save
/// directory therefore conflict even when they have different profile IDs.
/// Markers are deliberately never unlinked, avoiding two lock generations.
/// On normal exit or process loss, closing the descriptors releases the locks.
pub struct GameLease {
    _locks: Vec<Held>,
}
struct Held(File);
impl Drop for Held {
    fn drop(&mut self) {
        // Explicit unlock also releases any unexec'd fork clone of this open
        // file description. The OS still releases on a crash/last close.
        let _ = FileExt::unlock(&self.0);
    }
}
impl GameLease {
    /// Serialize short CLI operations on its own PID record. This never grants
    /// authority over a game launched independently by another frontend.
    pub fn command(marker: &Path) -> io::Result<Self> {
        Self::take(vec![marker.to_owned()])
    }
    pub fn acquire(payload: &Path, data: &Path) -> io::Result<Self> {
        Self::take(locks(payload, data)?)
    }
    fn take(paths: Vec<PathBuf>) -> io::Result<Self> {
        let mut files = Vec::new();
        for path in paths {
            let file =
                opened(&path, true)?.ok_or_else(|| io::Error::other("missing acquired lock"))?;
            FileExt::try_lock_exclusive(&file).map_err(|e| {
                if busy_err(&e) {
                    io::Error::new(
                        io::ErrorKind::WouldBlock,
                        format!("game files are in use: {}", path.display()),
                    )
                } else {
                    e
                }
            })?;
            files.push(Held(file));
        }
        Ok(Self { _locks: files })
    }
    /// Observation is non-creating. It never confers authority to stop a process.
    pub fn busy(payload: &Path, data: &Path) -> io::Result<bool> {
        for path in locks(payload, data)? {
            if let Some(file) = opened(&path, false)? {
                if let Err(e) = FileExt::try_lock_shared(&file) {
                    if busy_err(&e) {
                        return Ok(true);
                    }
                    return Err(e);
                }
                drop(Held(file));
            }
        }
        Ok(false)
    }
}
