//! Native nonblocking range locks, per independently opened file description.
//! A zero length covers through future EOF as in the Android flock API.
use std::{fs::File, io};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Read,
    Write,
    Unlock,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    start: u64,
    end: u64,
    kind: Kind,
}
impl Range {
    pub fn new(start: u64, end: u64, kind: Kind) -> io::Result<Self> {
        if start >= end || end > i64::MAX as u64 + 1 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(Self { start, end, kind })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    Free,
    Conflict,
}
#[derive(Default)]
pub struct Locks {
    #[cfg(windows)]
    records: Vec<Range>,
    #[cfg(windows)]
    poisoned: bool,
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl Locks {
    pub fn query(&mut self, file: &File, range: Range) -> io::Result<Query> {
        let l = linux::apply(file, range, 36)?;
        match l.kind {
            2 => Ok(Query::Free),
            0 | 1 => Ok(Query::Conflict),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
    pub fn set(&mut self, file: &File, range: Range) -> io::Result<()> {
        linux::apply(file, range, 37).map(|_| ())
    }
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux {
    use super::*;
    use std::os::fd::AsRawFd;
    #[repr(C)]
    pub(super) struct Flock {
        pub kind: i16,
        whence: i16,
        start: i64,
        len: i64,
        pid: i32,
    }
    const _: () = assert!(std::mem::size_of::<Flock>() == 32);
    extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    pub(super) fn apply(file: &File, r: Range, cmd: i32) -> io::Result<Flock> {
        let mut l = Flock {
            kind: match r.kind {
                Kind::Read => 0,
                Kind::Write => 1,
                Kind::Unlock => 2,
            },
            whence: 0,
            start: r.start as i64,
            len: if r.end == i64::MAX as u64 + 1 {
                0
            } else {
                (r.end - r.start) as i64
            },
            pid: 0,
        };
        // SAFETY: Linux x64 OFD fcntl commands use a pointer to glibc LP64 flock.
        // File is a uniquely opened description; operation is nonblocking.
        let r = unsafe { fcntl(file.as_raw_fd(), cmd, &mut l as *mut Flock) };
        if r < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(l)
        }
    }
}
#[cfg(windows)]
impl Locks {
    pub fn query(&mut self, file: &File, range: Range) -> io::Result<Query> {
        if self.poisoned {
            return Err(io::Error::other("range-lock rollback failed"));
        }
        // Own locks do not conflict with own query. The predecessor queried by
        // taking and releasing a real host range lock; reject overlapping own
        // range query instead of pretending external freedom.
        if self
            .records
            .iter()
            .any(|r| r.start < range.end && range.start < r.end)
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        match win::lock(file, range) {
            Ok(()) => {
                if let Err(e) = win::unlock(file, range) {
                    self.poisoned = true;
                    return Err(e);
                }
                Ok(Query::Free)
            }
            Err(e) if e.raw_os_error() == Some(33) => Ok(Query::Conflict),
            Err(e) => Err(e),
        }
    }
    pub fn set(&mut self, file: &File, range: Range) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other("range-lock rollback failed"));
        }
        if self.records.len() >= 4096 {
            return Err(io::ErrorKind::OutOfMemory.into());
        }
        let mut desired = Vec::new();
        for &r in &self.records {
            if r.start >= range.end || r.end <= range.start {
                desired.push(r);
                continue;
            }
            if r.start < range.start {
                desired.push(Range {
                    end: range.start,
                    ..r
                });
            }
            if r.end > range.end {
                desired.push(Range {
                    start: range.end,
                    ..r
                });
            }
        }
        if range.kind != Kind::Unlock {
            desired.push(range);
        }
        desired.sort_unstable_by_key(|r| r.start);
        let mut merged: Vec<Range> = Vec::new();
        for r in desired {
            if let Some(last) = merged.last_mut() {
                if last.end == r.start && last.kind == r.kind {
                    last.end = r.end;
                    continue;
                }
            }
            merged.push(r);
        }
        for (released, &r) in self.records.iter().enumerate() {
            if let Err(e) = win::unlock(file, r) {
                for &old in &self.records[..released] {
                    if win::lock(file, old).is_err() {
                        self.poisoned = true;
                    }
                }
                return if self.poisoned {
                    Err(io::Error::other("range-lock rollback failed"))
                } else {
                    Err(e)
                };
            }
        }
        for (acquired, &r) in merged.iter().enumerate() {
            if let Err(e) = win::lock(file, r) {
                for &got in &merged[..acquired] {
                    if win::unlock(file, got).is_err() {
                        self.poisoned = true;
                    }
                }
                for &old in &self.records {
                    if win::lock(file, old).is_err() {
                        self.poisoned = true;
                    }
                }
                return if self.poisoned {
                    Err(io::Error::other("range-lock rollback failed"))
                } else {
                    Err(e)
                };
            }
        }
        self.records = merged;
        Ok(())
    }
}
#[cfg(windows)]
mod win {
    use super::*;
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    #[repr(C)]
    struct Overlapped {
        internal: usize,
        high: usize,
        offset: u32,
        offset_hi: u32,
        event: *mut c_void,
    }
    const _: () = assert!(std::mem::size_of::<Overlapped>() == 32);
    #[link(name = "kernel32")]
    extern "system" {
        fn LockFileEx(
            file: *mut c_void,
            flags: u32,
            reserved: u32,
            lo: u32,
            hi: u32,
            overlapped: *mut Overlapped,
        ) -> i32;
        fn UnlockFileEx(
            file: *mut c_void,
            reserved: u32,
            lo: u32,
            hi: u32,
            overlapped: *mut Overlapped,
        ) -> i32;
    }
    fn fields(r: Range) -> (u32, u32, Overlapped) {
        let n = r.end - r.start;
        (
            n as u32,
            (n >> 32) as u32,
            Overlapped {
                internal: 0,
                high: 0,
                offset: r.start as u32,
                offset_hi: (r.start >> 32) as u32,
                event: std::ptr::null_mut(),
            },
        )
    }
    pub(super) fn lock(file: &File, r: Range) -> io::Result<()> {
        let (lo, hi, mut o) = fields(r);
        // SAFETY: mounted file is synchronous (FILE_SYNCHRONOUS_IO_NONALERT);
        // FAIL_IMMEDIATELY prevents pending lock request using borrowed OVERLAPPED.
        let rc = unsafe {
            LockFileEx(
                file.as_raw_handle(),
                1 | if r.kind == Kind::Write { 2 } else { 0 },
                0,
                lo,
                hi,
                &mut o,
            )
        };
        if rc == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    pub(super) fn unlock(file: &File, r: Range) -> io::Result<()> {
        let (lo, hi, mut o) = fields(r);
        let rc = unsafe { UnlockFileEx(file.as_raw_handle(), 0, lo, hi, &mut o) };
        if rc == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}
#[cfg(not(any(all(target_os = "linux", target_arch = "x86_64"), windows)))]
impl Locks {
    pub fn query(&mut self, _: &File, _: Range) -> io::Result<Query> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn set(&mut self, _: &File, _: Range) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
