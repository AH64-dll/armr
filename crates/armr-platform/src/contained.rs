//! Open files relative to a trusted, pre-opened application directory. No
//! guessed absolute host paths or check-then-use path canonicalization.
//! Caller owns dedicated roots; untrusted host processes must not move a
//! mounted directory tree or create special files/hard links within it.
use std::{fs::File, io};
#[derive(Debug, Clone, Copy)]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}
#[derive(Debug, Clone, Copy)]
pub struct Open {
    pub access: Access,
    pub create: bool,
    pub exclusive: bool,
    pub truncate: bool,
    pub mode: u32,
}
pub struct Directory(File);
impl Directory {
    pub fn new(root: File) -> io::Result<Self> {
        check_dir(&root)?;
        Ok(Self(root))
    }
    /// Guest path components must be actual names, not traversal, host-prefix,
    /// or separator syntax. Each parent is opened relative to a retained handle.
    pub fn open(&self, parts: &[&[u8]], opt: Open) -> io::Result<File> {
        let (leaf, parents) = parts.split_last().ok_or(io::ErrorKind::InvalidInput)?;
        if parts.len() > 128 || parts.iter().any(|c| !valid(c)) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if opt.truncate && matches!(opt.access, Access::Read) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut dir = self.0.try_clone()?;
        for parent in parents {
            let next = backend::open_child(&dir, parent, None)?;
            check_dir(&next)?;
            dir = next;
        }
        let f = backend::open_child(&dir, leaf, Some(opt))?;
        let metadata = super::metadata::regular(&f)?;
        // No externally writable hardlink aliases admitted to this namespace.
        if metadata.links != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if opt.truncate {
            f.set_len(0)?;
        }
        Ok(f)
    }
}
fn valid(c: &[u8]) -> bool {
    !c.is_empty()
        && c.len() <= 255
        && c != b"."
        && c != b".."
        && !matches!(c.last(), Some(b'.' | b' '))
        && !c.iter().any(|&v| {
            v < 32
                || matches!(
                    v,
                    b'/' | b'\\' | b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|'
                )
        })
}
fn check_dir(file: &File) -> io::Result<()> {
    let m = file.metadata()?;
    if !m.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod backend {
    use super::*;
    use std::{
        ffi::{c_char, CString},
        os::fd::{AsRawFd, FromRawFd},
    };
    extern "C" {
        fn openat(dir: i32, name: *const c_char, flags: i32, ...) -> i32;
    }
    pub(super) fn open_child(dir: &File, component: &[u8], opt: Option<Open>) -> io::Result<File> {
        let name = CString::new(component).map_err(|_| io::ErrorKind::InvalidInput)?;
        // Linux x86-64 constants. O_NONBLOCK avoids blocking on unexpected FIFOs;
        // O_NOFOLLOW rejects symlinks. No destructive O_TRUNC before metadata.
        const COMMON: i32 = 0x80000 | 0x20000 | 0x800;
        let (flags, mode) = if let Some(o) = opt {
            let a = match o.access {
                Access::Read => 0,
                Access::Write => 1,
                Access::ReadWrite => 2,
            };
            (
                COMMON
                    | a
                    | if o.create {
                        0x40 | if o.exclusive { 0x80 } else { 0 }
                    } else {
                        0
                    },
                o.mode & 0o777,
            )
        } else {
            (COMMON | 0x10000, 0)
        };
        // SAFETY: parent owns a live fd; name is NUL-terminated; Linux openat accepts
        // a promoted unsigned mode argument when creating entries. Returned fd is unique.
        let fd = unsafe { openat(dir.as_raw_fd(), name.as_ptr(), flags, mode) };
        if fd < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(unsafe { File::from_raw_fd(fd) })
        }
    }
}
#[cfg(all(windows, target_arch = "x86_64"))]
mod backend {
    use super::*;
    use std::{
        ffi::c_void,
        os::windows::io::{AsRawHandle, FromRawHandle},
    };
    type Handle = *mut c_void;
    #[repr(C)]
    struct UnicodeString {
        len: u16,
        max: u16,
        buffer: *mut u16,
    }
    #[repr(C)]
    struct ObjectAttributes {
        len: u32,
        root: Handle,
        name: *mut UnicodeString,
        attrs: u32,
        sd: *mut c_void,
        qos: *mut c_void,
    }
    #[repr(C)]
    #[derive(Default)]
    struct StatusBlock {
        status: usize,
        info: usize,
    }
    const _: () = {
        assert!(std::mem::size_of::<UnicodeString>() == 16);
        assert!(std::mem::size_of::<ObjectAttributes>() == 48);
        assert!(std::mem::size_of::<StatusBlock>() == 16);
    };
    #[link(name = "ntdll")]
    extern "system" {
        fn NtCreateFile(
            handle: *mut Handle,
            desired: u32,
            attributes: *mut ObjectAttributes,
            status: *mut StatusBlock,
            size: *const i64,
            attrs: u32,
            share: u32,
            disposition: u32,
            options: u32,
            ea: *const c_void,
            ea_size: u32,
        ) -> i32;
        fn RtlNtStatusToDosError(status: i32) -> u32;
    }
    pub(super) fn open_child(dir: &File, component: &[u8], opt: Option<Open>) -> io::Result<File> {
        let mut chars = std::str::from_utf8(component)
            .map_err(|_| io::ErrorKind::InvalidInput)?
            .encode_utf16()
            .collect::<Vec<_>>();
        let len = u16::try_from(chars.len() * 2).map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut name = UnicodeString {
            len,
            max: len,
            buffer: chars.as_mut_ptr(),
        };
        let mut attrs = ObjectAttributes {
            len: 48,
            root: dir.as_raw_handle(),
            name: &mut name,
            attrs: 0,
            sd: std::ptr::null_mut(),
            qos: std::ptr::null_mut(),
        };
        let mut status = StatusBlock::default();
        let mut h = std::ptr::null_mut();
        let (access, disposition, kind) = if let Some(o) = opt {
            let rights = match o.access {
                Access::Read => 0x80000000,
                Access::Write => 0x40000000,
                Access::ReadWrite => 0xc0000000,
            };
            (
                rights | 0x80,
                if o.create {
                    if o.exclusive {
                        2
                    } else {
                        3
                    }
                } else {
                    1
                },
                0x40,
            )
        } else {
            (0x20 | 0x01 | 0x80, 1, 1)
        };
        // SAFETY: exact x64 NT structures; root is a live directory handle;
        // name has safe UTF-16 length and one component; all outputs valid.
        // FILE_OPEN_REPARSE_POINT: never follow the final name's reparse target.
        let rc = unsafe {
            NtCreateFile(
                &mut h,
                access | 0x100000,
                &mut attrs,
                &mut status,
                std::ptr::null(),
                0x80,
                7,
                disposition,
                kind | 0x20 | 0x200000,
                std::ptr::null(),
                0,
            )
        };
        if rc < 0 {
            return Err(io::Error::from_raw_os_error(
                unsafe { RtlNtStatusToDosError(rc) } as i32,
            ));
        }
        if h.is_null() || h as isize == -1 {
            return Err(io::Error::other("invalid NT returned file handle"));
        }
        // SAFETY: successful NtCreateFile transfers exclusive ownership of a live handle.
        Ok(unsafe { File::from_raw_handle(h) })
    }
}
#[cfg(not(any(
    all(target_os = "linux", target_arch = "x86_64"),
    all(windows, target_arch = "x86_64")
)))]
mod backend {
    use super::*;
    pub(super) fn open_child(_: &File, _: &[u8], _: Option<Open>) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
