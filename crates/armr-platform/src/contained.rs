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
/// A bounded directory snapshot entry; type is Android/Linux DT_*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub inode: u64,
    pub kind: u8,
    pub name: Vec<u8>,
}
#[derive(Clone, Copy)]
pub enum Remove {
    File,
    Directory,
    Either,
}
pub struct Directory {
    root: File,
    gate: std::sync::Mutex<()>,
}
impl Directory {
    pub fn new(root: File) -> io::Result<Self> {
        check_dir(&root)?;
        Ok(Self {
            root,
            gate: std::sync::Mutex::new(()),
        })
    }
    /// Retain every parent handle across resolution; never use an ambient
    /// host pathname for traversal, metadata, enumeration or mutation.
    pub fn open_directory(&self, parts: &[&[u8]]) -> io::Result<File> {
        if parts.len() > 128 || parts.iter().any(|c| !valid(c)) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut dir = self.root.try_clone()?;
        for part in parts {
            let next = backend::open_child(&dir, part, None)?;
            check_dir(&next)?;
            dir = next;
        }
        Ok(dir)
    }
    fn parent<'a>(&self, parts: &'a [&'a [u8]]) -> io::Result<(File, &'a [u8])> {
        let (leaf, parents) = parts.split_last().ok_or(io::ErrorKind::InvalidInput)?;
        if !valid(leaf) || parts.len() > 128 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok((self.open_directory(parents)?, *leaf))
    }
    pub fn mkdir(&self, parts: &[&[u8]], mode: u32) -> io::Result<()> {
        let _gate = self
            .gate
            .lock()
            .map_err(|_| io::Error::other("directory gate poisoned"))?;
        let (dir, leaf) = self.parent(parts)?;
        backend::mkdir(&dir, leaf, mode & 0o777)
    }
    pub fn remove(&self, parts: &[&[u8]], kind: Remove) -> io::Result<()> {
        let _gate = self
            .gate
            .lock()
            .map_err(|_| io::Error::other("directory gate poisoned"))?;
        let (dir, leaf) = self.parent(parts)?;
        backend::remove(&dir, leaf, kind)
    }
    pub fn rename(&self, old: &[&[u8]], new: &[&[u8]]) -> io::Result<()> {
        let _gate = self
            .gate
            .lock()
            .map_err(|_| io::Error::other("directory gate poisoned"))?;
        let (from, leaf) = self.parent(old)?;
        let (to, name) = self.parent(new)?;
        backend::rename(&from, leaf, &to, name)
    }
    /// Snapshot of actual names in one admitted directory. Dotdot is virtual
    /// metadata only, never permits parent traversal. Cap includes dot entries.
    pub fn entries(&self, parts: &[&[u8]], limit: usize) -> io::Result<Vec<Entry>> {
        // Windows root duplicates share an enumeration position; restart and
        // continuation must remain in one transaction relative to this owner.
        let _gate = self
            .gate
            .lock()
            .map_err(|_| io::Error::other("directory gate poisoned"))?;
        if !(2..=4096).contains(&limit) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let dir = self.open_directory(parts)?;
        let inode = super::metadata::directory(&dir)?.inode;
        let mut tail = backend::entries(&dir, limit - 2)?;
        tail.sort_by(|a, b| a.name.cmp(&b.name));
        let mut out = vec![
            Entry {
                inode,
                kind: 4,
                name: b".".to_vec(),
            },
            Entry {
                inode: 0,
                kind: 4,
                name: b"..".to_vec(),
            },
        ];
        out.extend(tail);
        Ok(out)
    }
    /// Guest path components must be actual names, not traversal, host-prefix,
    /// or separator syntax. Each parent is opened relative to a retained handle.
    pub fn open(&self, parts: &[&[u8]], opt: Open) -> io::Result<File> {
        let _gate = self
            .gate
            .lock()
            .map_err(|_| io::Error::other("directory gate poisoned"))?;
        if opt.truncate && matches!(opt.access, Access::Read) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (dir, leaf) = self.parent(parts)?;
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
/// Host-equivalent component comparison for protected virtual namespace
/// aliases. Windows filesystem case-insensitivity must not let one spell a
/// nested mount/grant differently and access its hidden parent entry.
pub fn names_equivalent(a: &[u8], b: &[u8]) -> io::Result<bool> {
    #[cfg(windows)]
    {
        if a.is_ascii() && b.is_ascii() {
            return Ok(a.eq_ignore_ascii_case(b));
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn CompareStringOrdinal(
                a: *const u16,
                alen: i32,
                b: *const u16,
                blen: i32,
                ignore_case: i32,
            ) -> i32;
        }
        let a = std::str::from_utf8(a)
            .map_err(|_| io::ErrorKind::InvalidInput)?
            .encode_utf16()
            .collect::<Vec<_>>();
        let b = std::str::from_utf8(b)
            .map_err(|_| io::ErrorKind::InvalidInput)?
            .encode_utf16()
            .collect::<Vec<_>>();
        let alen = i32::try_from(a.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        let blen = i32::try_from(b.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        let rc = unsafe { CompareStringOrdinal(a.as_ptr(), alen, b.as_ptr(), blen, 1) };
        if rc == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(rc == 2)
        }
    }
    #[cfg(not(windows))]
    {
        Ok(a == b)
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
        os::fd::{AsRawFd, FromRawFd, IntoRawFd},
    };
    extern "C" {
        fn openat(dir: i32, name: *const c_char, flags: i32, ...) -> i32;
        fn mkdirat(dir: i32, name: *const c_char, mode: u32) -> i32;
        fn unlinkat(dir: i32, name: *const c_char, flags: i32) -> i32;
        fn renameat(old: i32, oldname: *const c_char, new: i32, newname: *const c_char) -> i32;
        fn fdopendir(fd: i32) -> *mut std::ffi::c_void;
        fn readdir(dir: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn closedir(dir: *mut std::ffi::c_void) -> i32;
        fn close(fd: i32) -> i32;
        fn __errno_location() -> *mut i32;
    }
    fn name(component: &[u8]) -> io::Result<CString> {
        CString::new(component).map_err(|_| io::ErrorKind::InvalidInput.into())
    }
    fn result(rc: i32) -> io::Result<()> {
        if rc < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    fn check_entry(dir: &File, leaf: &CString) -> io::Result<bool> {
        // O_PATH|O_NOFOLLOW|O_CLOEXEC. Metadata lookup does not follow a link
        // or open a named device for I/O before identifying its entry type.
        let fd = unsafe { openat(dir.as_raw_fd(), leaf.as_ptr(), 0x200000 | 0x20000 | 0x80000) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let f = unsafe { File::from_raw_fd(fd) };
        let m = f.metadata()?;
        if m.is_dir() {
            return Ok(true);
        }
        if !m.is_file() || super::super::metadata::regular(&f)?.links != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(false)
    }
    pub(super) fn mkdir(dir: &File, leaf: &[u8], mode: u32) -> io::Result<()> {
        let leaf = name(leaf)?;
        result(unsafe { mkdirat(dir.as_raw_fd(), leaf.as_ptr(), mode) })
    }
    pub(super) fn remove(dir: &File, leaf: &[u8], kind: Remove) -> io::Result<()> {
        let leaf = name(leaf)?;
        let is_dir = check_entry(dir, &leaf)?;
        match (kind, is_dir) {
            (Remove::File, true) => return Err(io::Error::from_raw_os_error(21)),
            (Remove::Directory, false) => return Err(io::Error::from_raw_os_error(20)),
            _ => {}
        }
        result(unsafe {
            unlinkat(
                dir.as_raw_fd(),
                leaf.as_ptr(),
                if is_dir { 0x200 } else { 0 },
            )
        })
    }
    pub(super) fn rename(from: &File, leaf: &[u8], to: &File, target: &[u8]) -> io::Result<()> {
        let leaf = name(leaf)?;
        let target = name(target)?;
        check_entry(from, &leaf)?;
        match check_entry(to, &target) {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        result(unsafe {
            renameat(
                from.as_raw_fd(),
                leaf.as_ptr(),
                to.as_raw_fd(),
                target.as_ptr(),
            )
        })
    }
    struct OpenDir(*mut std::ffi::c_void);
    impl Drop for OpenDir {
        fn drop(&mut self) {
            unsafe {
                closedir(self.0);
            }
        }
    }
    pub(super) fn entries(dir: &File, limit: usize) -> io::Result<Vec<Entry>> {
        // dup alone shares the Linux directory stream offset. Open an actual
        // independent handle via the existing trusted directory (internal ".").
        let fresh = open_child(dir, b".", None)?.into_raw_fd();
        let handle = unsafe { fdopendir(fresh) };
        if handle.is_null() {
            let e = io::Error::last_os_error();
            unsafe {
                close(fresh);
            };
            return Err(e);
        }
        let dir = OpenDir(handle);
        let mut out = Vec::new();
        let mut scanned = 0usize;
        loop {
            // readdir returns a native pointer valid only until next call. Copy
            // exactly the bounded Linux x64 record/name bytes immediately.
            let (entry, errno) = unsafe {
                let ep = __errno_location();
                let before = *ep;
                *ep = 0;
                let p = readdir(dir.0);
                let errno = *ep;
                *ep = before;
                (p, errno)
            };
            if entry.is_null() {
                if errno != 0 {
                    return Err(io::Error::from_raw_os_error(errno));
                }
                break;
            }
            scanned += 1;
            if scanned > 16384 {
                return Err(io::Error::from_raw_os_error(75));
            }
            let ptr = entry.cast::<u8>();
            let ino = unsafe { ptr.cast::<u64>().read_unaligned() };
            let record = unsafe { ptr.add(16).cast::<u16>().read_unaligned() } as usize;
            let kind = unsafe { *ptr.add(18) };
            if !(20..=280).contains(&record) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let raw = unsafe { std::slice::from_raw_parts(ptr.add(19), (record - 19).min(256)) };
            let end = raw
                .iter()
                .position(|&b| b == 0)
                .ok_or(io::ErrorKind::InvalidData)?;
            let component = &raw[..end];
            // Unsupported host-specific names stay hidden from the virtual
            // path namespace. Link entries may be named but are never followed.
            if !valid(component) {
                continue;
            }
            if out.len() >= limit {
                return Err(io::Error::from_raw_os_error(75));
            }
            out.push(Entry {
                inode: ino,
                kind,
                name: component.to_vec(),
            });
        }
        Ok(out)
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
        fn NtSetInformationFile(
            handle: Handle,
            status: *mut StatusBlock,
            info: *mut c_void,
            len: u32,
            class: u32,
        ) -> i32;
    }
    pub(super) fn open_child(dir: &File, component: &[u8], opt: Option<Open>) -> io::Result<File> {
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
        open_nt(dir, component, access, disposition, kind)
    }
    fn open_nt(
        dir: &File,
        component: &[u8],
        access: u32,
        disposition: u32,
        kind: u32,
    ) -> io::Result<File> {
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
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileInformationByHandle(file: Handle, class: i32, info: *mut c_void, len: u32)
            -> i32;
        fn GetFileInformationByHandleEx(
            file: Handle,
            class: i32,
            info: *mut c_void,
            len: u32,
        ) -> i32;
    }
    fn check_entry(file: &File) -> io::Result<bool> {
        use std::os::windows::fs::MetadataExt;
        let m = file.metadata()?;
        if m.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        if m.is_dir() {
            return Ok(true);
        }
        if !m.is_file() || super::super::metadata::regular(file)?.links != 1 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(false)
    }
    pub(super) fn mkdir(dir: &File, leaf: &[u8], _mode: u32) -> io::Result<()> {
        // Dedicated root ACL is actual Windows authority; POSIX mode bits
        // aren't materialized as a fabricated Windows permission mask.
        let file = open_nt(dir, leaf, 0x20 | 0x1 | 0x80, 2, 1)?;
        check_dir(&file)
    }
    pub(super) fn remove(dir: &File, leaf: &[u8], kind: Remove) -> io::Result<()> {
        let file = open_nt(dir, leaf, 0x10000 | 0x80, 1, 0)?;
        let is_dir = check_entry(&file)?;
        match (kind, is_dir) {
            (Remove::File, true) => return Err(io::ErrorKind::IsADirectory.into()),
            (Remove::Directory, false) => return Err(io::ErrorKind::NotADirectory.into()),
            _ => {}
        }
        // POSIX semantics free the name at once even while the guest still has
        // the file open; plain disposition keeps it "delete pending" until the
        // last close, so recreating the file fails. DELETE | POSIX_SEMANTICS.
        let mut flags = 3u32;
        // SAFETY: DELETE access requested on exact retained target; one u32
        // matches the documented FileDispositionInfoEx class 21.
        if unsafe {
            SetFileInformationByHandle(file.as_raw_handle(), 21, (&mut flags as *mut u32).cast(), 4)
        } != 0
        {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        // INVALID_FUNCTION, NOT_SUPPORTED, INVALID_PARAMETER: FAT/exFAT or an
        // older Windows without the extended class. Anything else is final.
        if !matches!(err.raw_os_error(), Some(1 | 50 | 87)) {
            return Err(err);
        }
        // FILE_DISPOSITION_INFO = one BOOLEAN. Native filesystem handles
        // last-handle deletion and rejects a nonempty directory.
        let mut value = 1u8;
        // SAFETY: DELETE access requested on exact retained target; 1-byte
        // structure matches documented FileDispositionInfo class 4.
        if unsafe {
            SetFileInformationByHandle(file.as_raw_handle(), 4, (&mut value as *mut u8).cast(), 1)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub(super) fn rename(from: &File, leaf: &[u8], to: &File, target: &[u8]) -> io::Result<()> {
        let source = open_nt(from, leaf, 0x10000 | 0x80, 1, 0)?;
        let source_is_dir = check_entry(&source)?;
        match open_nt(to, target, 0x80, 1, 0) {
            // rename(2) never replaces a file with a directory or vice versa.
            Ok(existing) => match (source_is_dir, check_entry(&existing)?) {
                (true, false) => return Err(io::ErrorKind::NotADirectory.into()),
                (false, true) => return Err(io::ErrorKind::IsADirectory.into()),
                _ => {}
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        #[repr(C)]
        struct RenameInfo {
            // ReplaceIfExists (BOOLEAN) for class 10, Flags (ULONG) for 65.
            flags: u32,
            root: Handle,
            name_len: u32,
            name: [u16; 256],
        }
        const _: () = {
            assert!(std::mem::offset_of!(RenameInfo, root) == 8);
            assert!(std::mem::offset_of!(RenameInfo, name_len) == 16);
            assert!(std::mem::offset_of!(RenameInfo, name) == 20);
        };
        let chars = std::str::from_utf8(target)
            .map_err(|_| io::ErrorKind::InvalidInput)?
            .encode_utf16()
            .collect::<Vec<_>>();
        if chars.len() >= 256 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut info = RenameInfo {
            flags: 0,
            root: to.as_raw_handle(),
            name_len: (chars.len() * 2) as u32,
            name: [0; 256],
        };
        info.name[..chars.len()].copy_from_slice(&chars);
        // FILE_RENAME_INFORMATION (FileRenameInformation = 10) relative to the
        // retained target directory handle. No ambient current-directory or
        // absolute fallback. The Win32 SetFileInformationByHandle wrapper
        // rejects a non-null RootDirectory with ERROR_INVALID_PARAMETER, so
        // this goes to the NT call that defines the relative form.
        // https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/ns-ntifs-_file_rename_information
        let mut set = |flags: u32, class: u32| {
            info.flags = flags;
            let mut status = StatusBlock::default();
            // SAFETY: live source handle opened with DELETE access; info is an
            // owned, correctly laid out FILE_RENAME_INFORMATION; status is valid.
            unsafe {
                NtSetInformationFile(
                    source.as_raw_handle(),
                    &mut status,
                    (&mut info as *mut RenameInfo).cast(),
                    std::mem::size_of::<RenameInfo>() as u32,
                    class,
                )
            }
        };
        // FileRenameInformationEx (65) with REPLACE_IF_EXISTS | POSIX_SEMANTICS
        // replaces a target the guest still has open, like rename(2).
        let mut rc = set(3, 65);
        // INVALID_INFO_CLASS, INVALID_PARAMETER, INVALID_DEVICE_REQUEST,
        // NOT_SUPPORTED: FAT/exFAT or an older Windows; use the plain form.
        if matches!(
            rc as u32,
            0xC000_0003 | 0xC000_000D | 0xC000_0010 | 0xC000_00BB
        ) {
            rc = set(1, 10);
        }
        if rc < 0 {
            return Err(io::Error::from_raw_os_error(
                // SAFETY: pure status-code translation.
                unsafe { RtlNtStatusToDosError(rc) } as i32,
            ));
        }
        Ok(())
    }
    #[repr(align(8))]
    struct QueryBuffer([u8; 65536]);
    pub(super) fn entries(dir: &File, limit: usize) -> io::Result<Vec<Entry>> {
        let mut out = Vec::new();
        let mut buffer = Box::new(QueryBuffer([0; 65536]));
        let mut class = 11; // FileIdBothDirectoryRestartInfo, then class 10.
        let mut scanned = 0usize;
        loop {
            buffer.0.fill(0);
            // SAFETY: actual admitted directory handle and aligned owned buffer.
            // https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_both_dir_info
            let success = unsafe {
                GetFileInformationByHandleEx(
                    dir.as_raw_handle(),
                    class,
                    buffer.0.as_mut_ptr().cast(),
                    buffer.0.len() as u32,
                )
            };
            if success == 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(18) {
                    break;
                } // ERROR_NO_MORE_FILES
                return Err(err);
            }
            class = 10;
            let mut at = 0usize;
            loop {
                scanned += 1;
                if scanned > 16384 {
                    return Err(io::Error::from_raw_os_error(534));
                }
                // FILE_ID_BOTH_DIR_INFO x64 fixed fields end at FileName (104).
                let remaining = buffer
                    .0
                    .get(at..)
                    .filter(|b| b.len() >= 104)
                    .ok_or(io::ErrorKind::InvalidData)?;
                let get = |i| u32::from_le_bytes(remaining[i..i + 4].try_into().unwrap());
                let next = get(0) as usize;
                let attributes = get(56);
                let len = get(60) as usize;
                let extent = if next == 0 { remaining.len() } else { next };
                if len == 0
                    || len % 2 != 0
                    || len > 510
                    || extent > remaining.len()
                    || extent < 104 + len
                    || next != 0 && next % 8 != 0
                {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                let wide = remaining[104..104 + len]
                    .chunks_exact(2)
                    .map(|b| u16::from_le_bytes(b.try_into().unwrap()))
                    .collect::<Vec<_>>();
                let name = String::from_utf16(&wide)
                    .map_err(|_| io::ErrorKind::InvalidData)?
                    .into_bytes();
                if valid(&name) {
                    if out.len() >= limit {
                        return Err(io::Error::from_raw_os_error(534));
                    }
                    let kind = if attributes & 0x400 != 0 {
                        10
                    } else if attributes & 0x10 != 0 {
                        4
                    } else {
                        8
                    };
                    let inode = u64::from_le_bytes(remaining[96..104].try_into().unwrap());
                    out.push(Entry { inode, kind, name });
                }
                if next == 0 {
                    break;
                }
                at = at.checked_add(next).ok_or(io::ErrorKind::InvalidData)?;
            }
        }
        Ok(out)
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
    pub(super) fn mkdir(_: &File, _: &[u8], _: u32) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub(super) fn remove(_: &File, _: &[u8], _: Remove) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub(super) fn rename(_: &File, _: &[u8], _: &File, _: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub(super) fn entries(_: &File, _: usize) -> io::Result<Vec<Entry>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
