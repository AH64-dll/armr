use super::*;
use cap_std::fs::Metadata;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn put(buf: &mut [u8], at: usize, n: u64) {
    buf[at..at + 8].copy_from_slice(&n.to_le_bytes());
}

fn stat(mode: u32, len: u64) -> [u8; 128] {
    let mut out = [0; 128];
    out[16..20].copy_from_slice(&mode.to_le_bytes());
    out[20] = 1;
    put(&mut out, 48, len);
    put(&mut out, 56, 4096);
    put(&mut out, 64, len.div_ceil(512));
    out
}
pub(super) fn disk(meta: Metadata, writable_mount: bool) -> Result<[u8; 128]> {
    // Real Unix permissions matter: SQLite creates its recovery journal with
    // its database's mode. Returning 0444 on a writable save prevents replay.
    #[cfg(unix)]
    let mode = cap_std::fs::MetadataExt::mode(&meta);
    #[cfg(windows)]
    let mode = {
        let kind = if meta.is_dir() {
            0o40000
        } else if meta.is_symlink() {
            0o120000
        } else {
            0o100000
        };
        let read = if meta.is_dir() || meta.is_symlink() {
            0o555
        } else {
            0o444
        };
        kind | read
            | if meta.permissions().readonly() {
                0
            } else {
                0o222
            }
    };
    let mode = if writable_mount { mode } else { mode & !0o222 };
    let mut out = stat(mode, meta.len());
    #[cfg(unix)]
    {
        use cap_std::fs::MetadataExt;
        put(&mut out, 0, meta.dev());
        put(&mut out, 8, meta.ino());
        out[20..24].copy_from_slice(&(meta.nlink() as u32).to_le_bytes());
        put(&mut out, 104, meta.ctime() as u64);
        put(&mut out, 112, meta.ctime_nsec() as u64);
    }
    #[cfg(windows)]
    {
        // The cap-std metadata was obtained through the mounted directory or
        // the already-open descriptor, not a re-opened ambient path. Its pinned
        // handle extension is used for its optional fields: the public high-level
        // adapter calls expect() here. Filesystems without an identity must
        // report unsupported, not alias every SQLite DB to device 0, inode 0.
        use cap_primitives::fs::_WindowsByHandle;
        let volume = _WindowsByHandle::volume_serial_number(&meta).ok_or(95)?;
        let index = _WindowsByHandle::file_index(&meta)
            .filter(|n| *n != 0)
            .ok_or(95)?;
        let links = _WindowsByHandle::number_of_links(&meta).ok_or(95)?;
        put(&mut out, 0, u64::from(volume));
        put(&mut out, 8, index);
        out[20..24].copy_from_slice(&links.to_le_bytes());
    }
    for (at, time) in [
        (72, meta.accessed()),
        (88, meta.modified()),
        (104, meta.created()),
    ] {
        if at == 104 && cfg!(unix) {
            continue;
        }
        if let Some(time) = time
            .ok()
            .and_then(|t| t.into_std().duration_since(UNIX_EPOCH).ok())
        {
            put(&mut out, at, time.as_secs());
            put(&mut out, at + 8, time.subsec_nanos().into());
        }
    }
    Ok(out)
}
impl Source {
    pub(super) fn stat(&self, writable_mount: bool) -> Result<[u8; 128]> {
        match self {
            Self::Disk(f) => disk(Metadata::from_file(f).map_err(errno)?, writable_mount),
            Self::Text(t) => Ok(stat(0o100444, t.get_ref().len() as u64)),
            Self::Reader(_) | Self::Writer(_) => Ok(stat(0o10600, 0)),
            Self::Event(_) | Self::Timer(_) | Self::Epoll(_) => Ok(stat(0o600, 0)),
            _ => Ok(stat(0o20444, 0)),
        }
    }
}
impl Files {
    pub(super) fn stat_path(&self, host: &Host, addr: u64, follow: bool) -> Result<[u8; 128]> {
        let name = self.name(host, addr)?;
        self.stat_at(host, relative::CWD, &name, follow)
    }
    pub(super) fn stat_at(
        &self,
        host: &Host,
        fd: i32,
        name: &str,
        follow: bool,
    ) -> Result<[u8; 128]> {
        if fd == relative::CWD || name.starts_with('/') {
            if let Some(source) = virtual_files::source(host, name) {
                return source.stat(false);
            }
        }
        self.at_location(fd, name, |dir, loc| {
            let meta = if follow {
                dir.metadata(loc.path)
            } else {
                dir.symlink_metadata(loc.path)
            };
            disk(meta.map_err(errno)?, loc.mount.writable)
        })
    }
}
impl Mount {
    pub(super) fn volume(&self, host: &Host, at: u64, vfs: bool) -> Result<()> {
        let space = fs2::statvfs(&self.root).map_err(errno)?;
        let unit = space.allocation_granularity().max(1);
        let mut out = [0; 120];
        put(&mut out, 8, unit);
        put(&mut out, 16, space.total_space() / unit);
        put(&mut out, 24, space.free_space() / unit);
        put(&mut out, 32, space.available_space() / unit);
        if vfs {
            put(&mut out, 0, unit);
            put(&mut out, 72, (!self.writable).into());
            put(&mut out, 80, 255);
            write(host, at, &out[..112])
        } else {
            put(&mut out, 0, crate::abi::volume_type(&self.dir));
            put(&mut out, 64, 255);
            put(&mut out, 72, unit);
            put(&mut out, 80, (!self.writable).into());
            write(host, at, &out)
        }
    }
}
pub(super) fn times(host: &Host, addr: u64, file: &File) -> Result<()> {
    let now = SystemTime::now();
    let mut times = std::fs::FileTimes::new();
    for i in 0..2 {
        let t = if addr == 0 {
            now
        } else {
            let at = addr
                .checked_add(16 * i)
                .filter(|v| *v <= u64::MAX - 8)
                .ok_or(14)?;
            let seconds = host.read_u64(at).ok_or(14)? as i64;
            match host.read_u64(at + 8).ok_or(14)? {
                1073741822 => continue,
                1073741823 => now,
                nanos if nanos < 1_000_000_000 => {
                    let d = Duration::from_secs(seconds.unsigned_abs());
                    let base = if seconds < 0 {
                        UNIX_EPOCH.checked_sub(d)
                    } else {
                        UNIX_EPOCH.checked_add(d)
                    };
                    base.and_then(|v| v.checked_add(Duration::from_nanos(nanos)))
                        .ok_or(75)?
                }
                _ => return Err(22),
            }
        };
        times = if i == 0 {
            times.set_accessed(t)
        } else {
            times.set_modified(t)
        };
    }
    file.set_times(times).map_err(errno)
}

impl Files {
    /// Resolve only absolute guest names inside a configured mount.
    pub fn mounted_size(&self, name: &str) -> Option<u64> {
        let metadata = self.mounted_metadata(name)?;
        metadata.is_file().then(|| metadata.len())
    }

    /// Read attributes through the same guest mount capability as native stat.
    /// Never resolve with the ambient process CWD or interpret host paths.
    pub(crate) fn mounted_metadata(&self, name: &str) -> Option<Metadata> {
        if !name.starts_with('/') || name.len() > self.max_path as usize || name.contains('\0') {
            return None;
        }
        let loc = self.location(name).ok()?;
        loc.mount.dir.metadata(loc.path).ok()
    }
}

impl Files {
    pub fn mounted_volume(&self, path: &str) -> Option<crate::jni::storage::Volume> {
        if !path.starts_with('/') || path.len() > self.max_path as usize || path.contains('\0') {
            return None;
        }
        let mount = self.location(path).ok()?.mount;
        let stats = fs2::statvfs(&mount.root).ok()?;
        Some(crate::jni::storage::Volume {
            total: stats.total_space(),
            free: stats.free_space(),
            available: stats.available_space(),
            unit: stats.allocation_granularity().max(1),
        })
    }
}
