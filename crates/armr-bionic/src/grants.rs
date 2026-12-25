//! Explicit regular-file grants and optional dedicated, pre-opened directory
//! mounts. Guest names never become unchecked ambient host paths.
use crate::{
    fd::{map_io, Access, Fds},
    Errno, GuestMemory,
};
use std::{collections::BTreeMap, fs::File};

const PATH_LIMIT: usize = 4096;
struct Grant {
    file: File,
    access: Access,
}
struct Mount {
    root: armr_platform::contained::Directory,
    writable: bool,
}
#[derive(Default)]
pub struct Grants {
    by_name: BTreeMap<Vec<u8>, Grant>,
    mounts: BTreeMap<Vec<u8>, Mount>,
}
impl Grants {
    /// The session owner pre-opens the exact allowed non-append file using
    /// trusted paths. The guest cannot grant itself a resource or change its rights.
    pub fn bind(&mut self, guest_name: &[u8], file: File, access: Access) -> Result<(), Errno> {
        validate(guest_name)?;
        if !file.metadata().map_err(map_io)?.is_file() {
            return Err(Errno::NOTSUP);
        }
        if self.by_name.contains_key(guest_name) {
            return Err(Errno(17));
        }
        if self.by_name.len() >= 4096 {
            return Err(Errno::MFILE);
        }
        self.by_name
            .insert(guest_name.to_vec(), Grant { file, access });
        Ok(())
    }
    /// The session owner supplies an application-controlled directory handle.
    /// The underlying tree must not be moved by untrusted host processes.
    pub fn mount(&mut self, prefix: &[u8], root: File, writable: bool) -> Result<(), Errno> {
        validate(prefix)?;
        if self.mounts.contains_key(prefix) {
            return Err(Errno(17));
        }
        if self.mounts.len() >= 128 {
            return Err(Errno::MFILE);
        }
        let root = armr_platform::contained::Directory::new(root).map_err(map_io)?;
        self.mounts
            .insert(prefix.to_vec(), Mount { root, writable });
        Ok(())
    }
    fn mounted<'a, 'b>(&'a self, name: &'b [u8]) -> Result<(&'a Mount, Vec<&'b [u8]>), Errno> {
        let (prefix, mount) = self
            .mounts
            .iter()
            .filter(|(p, _)| name.starts_with(p) && name.get(p.len()) == Some(&b'/'))
            .max_by_key(|(p, _)| p.len())
            .ok_or(Errno::NOENT)?;
        Ok((
            mount,
            name[prefix.len() + 1..].split(|&b| b == b'/').collect(),
        ))
    }
    fn mounted_open(
        &self,
        name: &[u8],
        access: Access,
        flags: u32,
        mode: u32,
    ) -> Result<(File, Access), Errno> {
        use armr_platform::contained::{Access as HostAccess, Open};
        let (mount, parts) = self.mounted(name)?;
        if !mount.writable && (access != Access::Read || flags & (0x40 | 0x200) != 0) {
            return Err(Errno(30));
        }
        let a = match access {
            Access::Read => HostAccess::Read,
            Access::Write => HostAccess::Write,
            Access::ReadWrite => HostAccess::ReadWrite,
        };
        let f = mount
            .root
            .open(
                &parts,
                Open {
                    access: a,
                    create: flags & 0x40 != 0,
                    exclusive: flags & 0x80 != 0,
                    truncate: flags & 0x200 != 0,
                    mode,
                },
            )
            .map_err(map_io)?;
        Ok((
            f,
            if mount.writable {
                Access::ReadWrite
            } else {
                Access::Read
            },
        ))
    }
    pub(crate) fn stat(&self, name: &[u8]) -> Result<[u8; 128], Errno> {
        validate(name)?;
        if name == b"/dev/urandom" {
            return Ok(crate::stat::random_bytes());
        }
        if let Some(grant) = self.by_name.get(name) {
            return crate::stat::bytes(&grant.file, grant.access);
        }
        let (file, rights) = self.mounted_open(name, Access::Read, 0, 0)?;
        crate::stat::bytes(&file, rights)
    }
    pub(crate) fn access(&self, name: &[u8], mode: u32) -> Result<(), Errno> {
        validate(name)?;
        if mode & !7 != 0 {
            return Err(Errno::INVAL);
        }
        if name == b"/dev/urandom" {
            return if mode & 3 == 0 {
                Ok(())
            } else {
                Err(Errno::ACCES)
            };
        }
        if mode & 1 != 0 {
            return Err(Errno::ACCES);
        }
        if let Some(grant) = self.by_name.get(name) {
            if mode & 2 != 0 && grant.access == Access::Read
                || mode & 4 != 0 && grant.access == Access::Write
            {
                return Err(Errno::ACCES);
            }
        } else {
            let access = match mode & 6 {
                2 => Access::Write,
                6 => Access::ReadWrite,
                _ => Access::Read,
            };
            self.mounted_open(name, access, 0, 0)?;
        }
        Ok(())
    }
    pub(crate) fn open(
        &self,
        name: &[u8],
        flags: u32,
        mode: u32,
        fds: &mut Fds,
    ) -> Result<i32, Errno> {
        validate(name)?;
        // Reserve descriptor availability before opening/truncating a file.
        let access = match flags & 3 {
            0 => Access::Read,
            1 => Access::Write,
            2 => Access::ReadWrite,
            _ => return Err(Errno::INVAL),
        };
        if flags & !(3 | 0x40 | 0x80 | 0x200 | 0x8000 | 0x20000 | 0x80000) != 0 {
            return Err(Errno::NOTSUP);
        }
        fds.check_available()?;
        if name == b"/dev/urandom" {
            if access != Access::Read || flags & (0x40 | 0x200) != 0 {
                return Err(Errno::ACCES);
            }
            return fds.grant_random(flags & 0x80000 != 0);
        }
        if let Some(grant) = self.by_name.get(name) {
            if flags & 0x40 != 0 && flags & 0x80 != 0 {
                return Err(Errno(17));
            }
            if flags & 0x200 != 0 {
                return Err(Errno::NOTSUP);
            }
            if grant.access != Access::ReadWrite && access != grant.access {
                return Err(Errno::ACCES);
            }
            let file = grant.file.try_clone().map_err(map_io)?;
            fds.grant_bound(file, access, grant.access, flags & 0x80000 != 0)
        } else {
            let (file, rights) = self.mounted_open(name, access, flags, mode)?;
            fds.grant_mounted(file, access, rights, flags & 0x80000 != 0)
        }
    }
}
fn validate(path: &[u8]) -> Result<(), Errno> {
    if path.is_empty() {
        return Err(Errno::NOENT);
    }
    if path.len() >= PATH_LIMIT {
        return Err(Errno(36));
    }
    if path.first() != Some(&b'/') || path.iter().any(|b| matches!(b, 0 | b'\\' | b':')) {
        return Err(Errno::ACCES);
    }
    if path[1..]
        .split(|&c| c == b'/')
        .any(|component| component.is_empty() || component == b"." || component == b"..")
    {
        return Err(Errno::ACCES);
    }
    Ok(())
}
pub(crate) fn guest_name(mem: &impl GuestMemory, addr: u64) -> Result<Vec<u8>, Errno> {
    let mut result = Vec::new();
    for i in 0..PATH_LIMIT {
        let mut b = [0];
        mem.read(addr.checked_add(i as u64).ok_or(Errno::FAULT)?, &mut b)?;
        if b[0] == 0 {
            return Ok(result);
        }
        result.push(b[0]);
    }
    Err(Errno(36))
}
