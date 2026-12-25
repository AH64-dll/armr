//! Translate actual host metadata; no ambient host path lookup.
use super::Stamp;
use std::{fs::File, io};
#[derive(Debug, Clone, Copy)]
pub struct RegularFile {
    pub device: u64,
    pub inode: u64,
    pub links: u64,
    pub permission_bits: u32,
    pub size: u64,
    pub block_size: u32,
    pub blocks: u64,
    pub accessed: Stamp,
    pub modified: Stamp,
    pub changed: Stamp,
}
#[cfg(target_os = "linux")]
fn metadata(file: &File, directory: bool) -> io::Result<RegularFile> {
    use std::os::linux::fs::MetadataExt;
    let m = file.metadata()?;
    if if directory { !m.is_dir() } else { !m.is_file() } {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(RegularFile {
        device: m.st_dev(),
        inode: m.st_ino(),
        links: m.st_nlink(),
        permission_bits: m.st_mode() & 0o777,
        size: m.st_size(),
        block_size: u32::try_from(m.st_blksize()).map_err(|_| io::ErrorKind::InvalidData)?,
        blocks: m.st_blocks(),
        accessed: Stamp::new(m.st_atime(), m.st_atime_nsec())?,
        modified: Stamp::new(m.st_mtime(), m.st_mtime_nsec())?,
        changed: Stamp::new(m.st_ctime(), m.st_ctime_nsec())?,
    })
}
#[cfg(windows)]
fn metadata(file: &File, directory: bool) -> io::Result<RegularFile> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        lo: u32,
        hi: u32,
    }
    impl FileTime {
        fn stamp(&self) -> io::Result<Stamp> {
            let ticks = i128::from(u64::from(self.lo) | (u64::from(self.hi) << 32))
                - 116444736000000000i128;
            Stamp::new(
                ticks.div_euclid(10_000_000) as i64,
                ticks.rem_euclid(10_000_000) as i64 * 100,
            )
        }
    }
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        attributes: u32,
        creation: FileTime,
        access: FileTime,
        write: FileTime,
        serial: u32,
        size_hi: u32,
        size_lo: u32,
        links: u32,
        inode_hi: u32,
        inode_lo: u32,
    }
    const _: () = assert!(std::mem::size_of::<Info>() == 52);
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandle(handle: *mut c_void, info: *mut Info) -> i32;
    }
    let mut m = Info::default();
    // SAFETY: live regular file handle; aligned output uses the exact Win32 layout.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut m) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if m.attributes & 0x400 != 0 || (m.attributes & 0x10 != 0) != directory {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let size = u64::from(m.size_lo) | (u64::from(m.size_hi) << 32);
    Ok(RegularFile {
        device: u64::from(m.serial),
        inode: u64::from(m.inode_lo) | (u64::from(m.inode_hi) << 32),
        links: u64::from(m.links),
        permission_bits: (if m.attributes & 1 != 0 { 0o444 } else { 0o666 })
            | if directory { 0o111 } else { 0 },
        size,
        block_size: 4096,
        blocks: size.div_ceil(512),
        accessed: m.access.stamp()?,
        modified: m.write.stamp()?,
        changed: m.creation.stamp()?,
    })
}
#[cfg(not(any(target_os = "linux", windows)))]
fn metadata(_: &File, _: bool) -> io::Result<RegularFile> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn regular(file: &File) -> io::Result<RegularFile> {
    metadata(file, false)
}
/// Actual directory handle metadata; regular-file admission remains strict.
pub fn directory(file: &File) -> io::Result<RegularFile> {
    metadata(file, true)
}
