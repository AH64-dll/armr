//! Android AArch64 LP64 stat64 fields, independent of Win32 LLP64 or glibc layout.
use crate::{
    fd::{map_io, Access},
    Errno,
};
use armr_platform::{metadata, Stamp};
use std::fs::File;
pub(crate) fn bytes(file: &File, access: Access) -> Result<[u8; 128], Errno> {
    encode(metadata::regular(file).map_err(map_io)?, access, false)
}
pub(crate) fn directory_bytes(file: &File, access: Access) -> Result<[u8; 128], Errno> {
    encode(metadata::directory(file).map_err(map_io)?, access, true)
}
fn encode(m: metadata::RegularFile, access: Access, directory: bool) -> Result<[u8; 128], Errno> {
    let mut b = [0; 128];
    fn put(b: &mut [u8], at: usize, v: u64) {
        b[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn timestamp(b: &mut [u8], at: usize, t: Stamp) {
        put(b, at, t.seconds as u64);
        put(b, at + 8, u64::from(t.nanoseconds));
    }
    put(&mut b, 0, m.device);
    put(&mut b, 8, m.inode);
    let rights = match access {
        Access::Read => 0o444,
        Access::Write => 0o222,
        Access::ReadWrite => 0o666,
    };
    let mode = (if directory { 0o040000u32 } else { 0o100000u32 })
        | (m.permission_bits & (rights | if directory { 0o111 } else { 0 }));
    let links = u32::try_from(m.links).map_err(|_| Errno::OVERFLOW)?;
    b[16..20].copy_from_slice(&mode.to_le_bytes());
    b[20..24].copy_from_slice(&links.to_le_bytes());
    // IDs are guest-local, not host UID/GID. Reserved fields stay zero.
    put(
        &mut b,
        48,
        i64::try_from(m.size).map_err(|_| Errno::OVERFLOW)? as u64,
    );
    b[56..60].copy_from_slice(
        &i32::try_from(m.block_size)
            .map_err(|_| Errno::OVERFLOW)?
            .to_le_bytes(),
    );
    put(
        &mut b,
        64,
        i64::try_from(m.blocks).map_err(|_| Errno::OVERFLOW)? as u64,
    );
    timestamp(&mut b, 72, m.accessed);
    timestamp(&mut b, 88, m.modified);
    timestamp(&mut b, 104, m.changed);
    Ok(b)
}

pub(crate) fn random_bytes() -> [u8; 128] {
    let mut b = [0; 128];
    b[16..20].copy_from_slice(&0o020444u32.to_le_bytes());
    b[20..24].copy_from_slice(&1u32.to_le_bytes());
    b[56..60].copy_from_slice(&4096u32.to_le_bytes());
    b
}
