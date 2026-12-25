//! Explicit regular-file grants and optional dedicated, pre-opened directory
//! mounts. Guest names never become unchecked ambient host paths.
use crate::{
    fd::{map_io, Access, Fds},
    Errno, GuestMemory,
};
use armr_platform::contained::{self, Entry, Remove};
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
        self.check_new_namespace(guest_name)?;
        if self
            .protected_names()
            .any(|name| byte_prefix(guest_name, name))
            || self.file_ancestor(guest_name)
        {
            return Err(Errno(20));
        }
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
        self.check_new_namespace(prefix)?;
        if self.file_ancestor(prefix) {
            return Err(Errno(20));
        }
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
    fn protected_names(&self) -> impl Iterator<Item = &[u8]> {
        self.by_name
            .keys()
            .chain(self.mounts.keys())
            .map(Vec::as_slice)
            .chain(std::iter::once(b"/dev/urandom".as_slice()))
    }
    fn check_new_namespace(&self, name: &[u8]) -> Result<(), Errno> {
        for protected in self.protected_names() {
            if equivalent_prefix(protected, name)? && equivalent_prefix(name, protected)? {
                return Err(Errno(17));
            }
            if equivalent_prefix(protected, name)? && !byte_prefix(protected, name)
                || equivalent_prefix(name, protected)? && !byte_prefix(name, protected)
            {
                return Err(Errno::ACCES);
            }
        }
        Ok(())
    }
    /// A case-insensitive Windows alias to a protected virtual namespace must
    /// not fall through to a hidden parent mount (Android names are exact).
    fn reject_alias(&self, name: &[u8]) -> Result<(), Errno> {
        #[cfg(windows)]
        for protected in self.protected_names() {
            if equivalent_prefix(protected, name)? && !byte_prefix(protected, name)
                || equivalent_prefix(name, protected)? && !byte_prefix(name, protected)
            {
                return Err(Errno::ACCES);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = name;
        }
        Ok(())
    }
    fn file_ancestor(&self, name: &[u8]) -> bool {
        name.iter().enumerate().any(|(i, b)| {
            i > 0
                && *b == b'/'
                && (self.by_name.contains_key(&name[..i]) || &name[..i] == b"/dev/urandom")
        })
    }
    fn directory_mount<'a, 'b>(
        &'a self,
        name: &'b [u8],
    ) -> Result<(&'a Mount, Vec<&'b [u8]>), Errno> {
        validate(name)?;
        self.reject_alias(name)?;
        if self.by_name.contains_key(name) || name == b"/dev/urandom" {
            return Err(Errno(20));
        }
        if let Some(mount) = self.mounts.get(name) {
            return Ok((mount, Vec::new()));
        }
        self.mounted(name)
    }
    fn directory_open(&self, name: &[u8]) -> Result<(File, Access), Errno> {
        let (mount, parts) = self.directory_mount(name)?;
        let f = mount.root.open_directory(&parts).map_err(map_io)?;
        Ok((
            f,
            if mount.writable {
                Access::ReadWrite
            } else {
                Access::Read
            },
        ))
    }
    /// Mutations can never replace exact grants, mount roots, or ancestors
    /// covering protected namespaces. A parent mount's writable flag is not
    /// permission to remove a nested read-only grant from the virtual schema.
    fn mutation<'a, 'b>(&'a self, name: &'b [u8]) -> Result<(&'a Mount, Vec<&'b [u8]>), Errno> {
        validate(name)?;
        self.reject_alias(name)?;
        for protected in self.protected_names() {
            if equivalent_prefix(name, protected)? {
                return Err(Errno::ACCES);
            }
        }
        let (mount, parts) = self.mounted(name)?;
        if !mount.writable {
            return Err(Errno(30));
        }
        Ok((mount, parts))
    }
    pub(crate) fn mkdir(&self, name: &[u8], mode: u32) -> Result<(), Errno> {
        if mode & !0o777 != 0 {
            return Err(Errno::INVAL);
        }
        if self.mounts.contains_key(name) {
            return Err(Errno(17));
        }
        let (m, parts) = self.mutation(name)?;
        m.root.mkdir(&parts, mode).map_err(map_io)
    }
    pub(crate) fn remove(&self, name: &[u8], kind: Remove) -> Result<(), Errno> {
        let (m, parts) = self.mutation(name)?;
        m.root.remove(&parts, kind).map_err(map_io)
    }
    pub(crate) fn rename(&self, old: &[u8], new: &[u8]) -> Result<(), Errno> {
        let (from, src) = self.mutation(old)?;
        let (to, dst) = self.mutation(new)?;
        if !std::ptr::eq(from, to) {
            return Err(Errno(18));
        }
        from.root.rename(&src, &dst).map_err(map_io)
    }
    pub(crate) fn entries(&self, name: &[u8]) -> Result<Vec<Entry>, Errno> {
        let (mount, parts) = self.directory_mount(name)?;
        let mut entries = mount.root.entries(&parts, 4096).map_err(map_io)?;
        // Overlay directly scoped virtual roots/grants on the actual directory
        // snapshot; never reveal a hidden case alias to a shadowed parent item.
        for (key, grant) in &self.by_name {
            if let Some(child) = direct_child(name, key) {
                let inode = armr_platform::metadata::regular(&grant.file)
                    .map_err(map_io)?
                    .inode;
                replace_entry(&mut entries, child, inode, 8)?;
            }
        }
        for (key, mount) in &self.mounts {
            if let Some(child) = direct_child(name, key) {
                let file = mount.root.open_directory(&[]).map_err(map_io)?;
                let inode = armr_platform::metadata::directory(&file)
                    .map_err(map_io)?
                    .inode;
                replace_entry(&mut entries, child, inode, 4)?;
            }
        }
        if let Some(child) = direct_child(name, b"/dev/urandom") {
            replace_entry(&mut entries, child, 0, 2)?;
        }
        // A case alias of even an indirect protected namespace is hidden.
        let mut filtered = Vec::new();
        for entry in entries {
            if entry.name == b"." || entry.name == b".." {
                filtered.push(entry);
                continue;
            }
            let mut full = name.to_vec();
            full.push(b'/');
            full.extend_from_slice(&entry.name);
            if self.reject_alias(&full).is_ok() {
                filtered.push(entry);
            }
        }
        filtered[2..].sort_by(|a, b| a.name.cmp(&b.name));
        Ok(filtered)
    }
    fn mounted<'a, 'b>(&'a self, name: &'b [u8]) -> Result<(&'a Mount, Vec<&'b [u8]>), Errno> {
        self.reject_alias(name)?;
        if self.file_ancestor(name) {
            return Err(Errno(20));
        }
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
        if self.mounts.contains_key(name) {
            return Err(Errno(21));
        }
        let (mount, parts) = self.mounted(name)?;
        if access != Access::Read || flags & (0x40 | 0x200) != 0 {
            // Mounted file mutation must not touch the physical entry that is
            // an ancestor of a separately protected virtual namespace.
            self.mutation(name)?;
        }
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
        self.reject_alias(name)?;
        if name == b"/dev/urandom" {
            return Ok(crate::stat::random_bytes());
        }
        if let Some(grant) = self.by_name.get(name) {
            return crate::stat::bytes(&grant.file, grant.access);
        }
        if self.mounts.contains_key(name) {
            let (file, rights) = self.directory_open(name)?;
            return crate::stat::directory_bytes(&file, rights);
        }
        match self.mounted_open(name, Access::Read, 0, 0) {
            Ok((file, rights)) => crate::stat::bytes(&file, rights),
            Err(e) if e == Errno::NOTSUP || e == Errno(21) => {
                let (file, rights) = self.directory_open(name)?;
                crate::stat::directory_bytes(&file, rights)
            }
            // Windows refuses to open a directory as a file with "access
            // denied" rather than EISDIR; try it as a directory, and keep the
            // original error if it is not one.
            #[cfg(windows)]
            Err(e) if e == Errno::ACCES => match self.directory_open(name) {
                Ok((file, rights)) => crate::stat::directory_bytes(&file, rights),
                Err(_) => Err(e),
            },
            Err(e) => Err(e),
        }
    }
    pub(crate) fn access(&self, name: &[u8], mode: u32) -> Result<(), Errno> {
        validate(name)?;
        self.reject_alias(name)?;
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
        if let Ok((file, rights)) = self.directory_open(name) {
            let bits = armr_platform::metadata::directory(&file)
                .map_err(map_io)?
                .permission_bits;
            if mode & 2 != 0 && rights == Access::Read {
                return Err(Errno(30));
            }
            if mode & 4 != 0 && bits & 0o444 == 0
                || mode & 2 != 0 && bits & 0o222 == 0
                || mode & 1 != 0 && bits & 0o111 == 0
            {
                return Err(Errno::ACCES);
            }
            return Ok(());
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
        self.reject_alias(name)?;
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
fn byte_prefix(prefix: &[u8], name: &[u8]) -> bool {
    prefix == name || name.starts_with(prefix) && name.get(prefix.len()) == Some(&b'/')
}
fn equivalent_prefix(prefix: &[u8], name: &[u8]) -> Result<bool, Errno> {
    if byte_prefix(prefix, name) {
        return Ok(true);
    }
    #[cfg(windows)]
    {
        let mut name = name.split(|&b| b == b'/').skip(1);
        for p in prefix.split(|&b| b == b'/').skip(1) {
            let Some(n) = name.next() else {
                return Ok(false);
            };
            if !contained::names_equivalent(p, n).map_err(map_io)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}
fn direct_child<'a>(parent: &[u8], name: &'a [u8]) -> Option<&'a [u8]> {
    if !name.starts_with(parent) || name.get(parent.len()) != Some(&b'/') {
        return None;
    }
    let child = &name[parent.len() + 1..];
    (!child.is_empty() && !child.contains(&b'/')).then_some(child)
}
fn replace_entry(
    entries: &mut Vec<Entry>,
    child: &[u8],
    inode: u64,
    kind: u8,
) -> Result<(), Errno> {
    if child.len() > 255 || child.contains(&0) {
        return Err(Errno::OVERFLOW);
    }
    let mut index = 2;
    while index < entries.len() {
        if contained::names_equivalent(&entries[index].name, child).map_err(map_io)? {
            entries.remove(index);
        } else {
            index += 1;
        }
    }
    if entries.len() >= 4096 {
        return Err(Errno::OVERFLOW);
    }
    entries.push(Entry {
        inode,
        kind,
        name: child.to_vec(),
    });
    Ok(())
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
