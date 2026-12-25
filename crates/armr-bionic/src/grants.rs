//! Explicit regular-file grants. Guest names only index this table: they are
//! never concatenated onto a host directory, opened by host path, or resolved
//! through symlinks. This first gate deliberately lacks directory/create support.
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
#[derive(Default)]
pub struct Grants {
    by_name: BTreeMap<Vec<u8>, Grant>,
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
    pub(crate) fn stat(&self, name: &[u8]) -> Result<[u8; 128], Errno> {
        validate(name)?;
        let grant = self.by_name.get(name).ok_or(Errno::NOENT)?;
        crate::stat::bytes(&grant.file, grant.access)
    }
    pub(crate) fn access(&self, name: &[u8], mode: u32) -> Result<(), Errno> {
        validate(name)?;
        if mode & !7 != 0 {
            return Err(Errno::INVAL);
        }
        let grant = self.by_name.get(name).ok_or(Errno::NOENT)?;
        if mode & 1 != 0
            || (mode & 2 != 0 && grant.access == Access::Read)
            || (mode & 4 != 0 && grant.access == Access::Write)
        {
            return Err(Errno::ACCES);
        }
        Ok(())
    }
    pub(crate) fn open(&self, name: &[u8], flags: u32, fds: &mut Fds) -> Result<i32, Errno> {
        validate(name)?;
        // Allow Android O_LARGEFILE, O_NOFOLLOW (no links in this namespace),
        // O_CLOEXEC and the access mode. Refuse creation, truncation, append,
        // O_DIRECTORY etc. rather than turning them into successful ordinary opens.
        let access = match flags & 3 {
            0 => Access::Read,
            1 => Access::Write,
            2 => Access::ReadWrite,
            _ => return Err(Errno::INVAL),
        };
        if flags & !(3 | 0x8000 | 0x20000 | 0x80000) != 0 {
            return Err(Errno::NOTSUP);
        }
        let grant = self.by_name.get(name).ok_or(Errno::NOENT)?;
        if grant.access != Access::ReadWrite && access != grant.access {
            return Err(Errno::ACCES);
        }
        fds.grant_regular(
            grant.file.try_clone().map_err(map_io)?,
            access,
            (flags & 0x80000) != 0,
        )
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
