//! Directory-relative Android operations on a live mounted capability.
//! Retaining the directory itself (not reconstructing its old pathname) is
//! essential: apps can publish/rename a save directory while it stays open.
use super::*;
use cap_std::fs::DirBuilder;
pub(super) const CWD: i32 = -100;
const NOFOLLOW: u64 = 0x100;
const REMOVEDIR: u64 = 0x200;
const NO_AUTOMOUNT: u64 = 0x800;
const EMPTY_PATH: u64 = 0x1000;

impl Files {
    pub(super) fn at_location<T>(
        &self,
        fd: i32,
        name: &str,
        apply: impl FnOnce(&Dir, Location<'_>) -> Result<T>,
    ) -> Result<T> {
        if name.is_empty() {
            return Err(2);
        }
        if fd == CWD || name.starts_with('/') {
            let path = if name == "." {
                self.cwd.clone()
            } else {
                self.route(name)
            };
            let loc = self.location(&path)?;
            return apply(&loc.mount.dir, loc);
        }
        let record = self.record(fd)?;
        let (cap, mount) = {
            let file = lock(&record);
            let disk = file.disk().map_err(|_| 20)?;
            if !disk.metadata().map_err(errno)?.is_dir() {
                return Err(20);
            }
            let mount = file.mount.and_then(|i| self.mounts.get(i)).ok_or(9)?;
            (Dir::from_std_file(disk.try_clone().map_err(errno)?), mount)
        };
        // Same mount policy as the other guest operations. Never resolve a
        // path containing '..' through the ambient host working directory.
        if name != "."
            && (name.contains(['\\', ':']) || name.split('/').any(|p| matches!(p, "" | "." | "..")))
        {
            return Err(13);
        }
        apply(&cap, Location { mount, path: name })
    }
    fn mkdir_at(&self, fd: i32, name: &str, mode: u64) -> Result<()> {
        if mode & !0o7777 != 0 {
            return Err(22);
        }
        self.at_location(fd, name, |dir, loc| {
            if loc.path == "." {
                return Err(17);
            }
            loc.writable()?;
            let mut builder = DirBuilder::new();
            builder.recursive(false);
            #[cfg(unix)]
            {
                use cap_std::fs::DirBuilderExt;
                builder.mode(mode as u32 & 0o777);
            }
            dir.create_dir_with(loc.path, &builder).map_err(errno)
        })
    }
    fn unlink_at(&self, fd: i32, name: &str, flags: u64) -> Result<()> {
        if flags & !REMOVEDIR != 0 {
            return Err(22);
        }
        self.at_location(fd, name, |dir, loc| {
            loc.writable()?;
            if flags == REMOVEDIR {
                dir.remove_dir(loc.path)
            } else {
                dir.remove_file(loc.path)
            }
            .map_err(errno)
        })
    }
    pub(super) fn relative_op(&self, host: &Host, op: &str, [a, b, c, d]: [u64; 4]) -> Result<u64> {
        let fd = a as i32;
        if matches!(op, "openat" | "openat64" | "__openat_2") {
            if op == "__openat_2" && c & 64 != 0 {
                return Err(22);
            }
            return self.open_at(host, fd, b, c, d);
        }
        let name = if matches!(op, "fstatat" | "fstatat64") && d & EMPTY_PATH != 0 {
            if b == 0 {
                String::new()
            } else {
                String::from_utf8(host.string(b, self.max_path + 1).ok_or(14)?).map_err(|_| 84)?
            }
        } else {
            self.name(host, b)?
        };
        match op {
            "mkdirat" => self.mkdir_at(fd, &name, c)?,
            "unlinkat" => self.unlink_at(fd, &name, c)?,
            "renameat" => {
                let dest = self.name(host, d)?;
                self.at_location(fd, &name, |from, src| {
                    self.at_location(c as i32, &dest, |to, dst| {
                        if !std::ptr::eq(src.mount, dst.mount) {
                            return Err(18);
                        }
                        src.writable()?;
                        dst.writable()?;
                        from.rename(src.path, to, dst.path).map_err(errno)
                    })
                })?;
            }
            "fstatat" | "fstatat64" => {
                if d & !(NOFOLLOW | NO_AUTOMOUNT | EMPTY_PATH) != 0 {
                    return Err(22);
                }
                if name.is_empty() && d & EMPTY_PATH != 0 {
                    if fd == CWD {
                        let loc = self.location(&self.cwd)?;
                        let meta = loc.mount.dir.metadata(loc.path).map_err(errno)?;
                        write(host, c, &metadata::disk(meta, loc.mount.writable)?)?;
                    } else {
                        return self.operation(host, "fstat", [a, c, 0, 0]);
                    }
                } else {
                    let stat = self.stat_at(host, fd, &name, d & NOFOLLOW == 0)?;
                    write(host, c, &stat)?;
                }
            }
            "faccessat" => {
                // Match the supported access(2) modes rather than pretending
                // the host can grant execution or modification authority.
                if d & !NOFOLLOW != 0 {
                    return Err(22);
                }
                if c & !4 != 0 {
                    return Err(13);
                }
                self.stat_at(host, fd, &name, d & NOFOLLOW == 0)?;
            }
            _ => return Err(38),
        }
        Ok(0)
    }
}
