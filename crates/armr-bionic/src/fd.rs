//! Capabilities are handed in by the host, never opened using unchecked guest strings.
//! Only regular files are admitted, not terminals, devices, sockets, or pipes.
use crate::Errno;
use std::{
    collections::BTreeMap,
    fs::File,
    io,
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}
pub(crate) fn map_io(e: io::Error) -> Errno {
    // Exact Linux errno values are also Android's for these I/O errors; do not
    // reinterpret Win32 error numbers as errno.
    #[cfg(target_os = "linux")]
    if let Some(code) = e.raw_os_error() {
        if (1..=133).contains(&code) {
            return Errno(code);
        }
    }
    #[cfg(windows)]
    if let Some(code) = e.raw_os_error() {
        match code {
            2 | 3 => return Errno::NOENT,
            5 | 32 => return Errno::ACCES,
            6 => return Errno::BADF,
            8 | 14 => return Errno(12),
            19 => return Errno(30),
            39 | 112 => return Errno(28),
            50 => return Errno::NOTSUP,
            80 | 183 => return Errno(17),
            87 => return Errno::INVAL,
            995 => return Errno::INTR,
            _ => {}
        }
    }
    match e.kind() {
        io::ErrorKind::PermissionDenied => Errno::ACCES,
        io::ErrorKind::InvalidInput => Errno::INVAL,
        io::ErrorKind::NotFound => Errno::NOENT,
        io::ErrorKind::Interrupted => Errno::INTR,
        io::ErrorKind::WouldBlock => Errno::AGAIN,
        io::ErrorKind::Unsupported => Errno::NOTSUP,
        _ => Errno::IO,
    }
}
pub(crate) struct OpenFile {
    file: File,
    access: Access,
    pos: u64,
}
impl OpenFile {
    fn new(file: File, access: Access) -> Result<Self, Errno> {
        let meta = file.metadata().map_err(map_io)?;
        if !meta.is_file() {
            return Err(Errno::NOTSUP);
        }
        Ok(Self {
            file,
            access,
            pos: 0,
        })
    }
    pub(crate) fn stat(&self) -> Result<[u8; 128], Errno> {
        crate::stat::bytes(&self.file, self.access)
    }
    pub(crate) fn truncate(&self, len: i64) -> Result<(), Errno> {
        if len < 0 {
            return Err(Errno::INVAL);
        }
        if self.access == Access::Read {
            return Err(Errno::BADF);
        }
        self.file.set_len(len as u64).map_err(map_io)
    }
    pub(crate) fn cursor(&self) -> u64 {
        self.pos
    }
    pub(crate) fn read(&mut self, out: &mut [u8], at: Option<u64>) -> Result<usize, Errno> {
        if self.access == Access::Write {
            return Err(Errno::BADF);
        }
        let pos = at.unwrap_or(self.pos);
        check_span(pos, out.len())?;
        let n = armr_platform::positioned::read_at(&self.file, out, pos).map_err(map_io)?;
        if at.is_none() {
            self.pos = pos + n as u64;
        }
        Ok(n)
    }
    pub(crate) fn write(&mut self, bytes: &[u8], at: Option<u64>) -> Result<usize, Errno> {
        if self.access == Access::Read {
            return Err(Errno::BADF);
        }
        let pos = at.unwrap_or(self.pos);
        check_span(pos, bytes.len())?;
        let n = armr_platform::positioned::write_at(&self.file, bytes, pos).map_err(map_io)?;
        if at.is_none() {
            self.pos = pos + n as u64;
        }
        Ok(n)
    }
    pub(crate) fn seek(&mut self, off: i64, whence: i32) -> Result<u64, Errno> {
        let base = match whence {
            0 => 0,
            1 => self.pos,
            2 => self.file.metadata().map_err(map_io)?.len(),
            _ => return Err(Errno::INVAL),
        };
        let pos = i128::from(base) + i128::from(off);
        if pos < 0 {
            return Err(Errno::INVAL);
        }
        if pos > i128::from(i64::MAX) {
            return Err(Errno::OVERFLOW);
        }
        self.pos = pos as u64;
        Ok(self.pos)
    }
    pub(crate) fn sync(&self) -> Result<(), Errno> {
        self.file.sync_all().map_err(map_io)
    }
}
fn check_span(pos: u64, len: usize) -> Result<(), Errno> {
    if pos
        .checked_add(len as u64)
        .filter(|&p| p <= i64::MAX as u64)
        .is_none()
    {
        Err(Errno::OVERFLOW)
    } else {
        Ok(())
    }
}
#[derive(Clone)]
struct Slot {
    file: Arc<Mutex<OpenFile>>,
    cloexec: bool,
}
pub struct Fds {
    slots: BTreeMap<i32, Slot>,
    limit: i32,
}
impl Default for Fds {
    fn default() -> Self {
        Self::new(1024)
    }
}
impl Fds {
    /// Upper bound is exclusive. Slots 0..2 are not auto-populated with host stdio.
    pub fn new(limit: i32) -> Self {
        Self {
            slots: BTreeMap::new(),
            limit: limit.clamp(3, 65536),
        }
    }
    fn alloc(&self) -> Result<i32, Errno> {
        (3..self.limit)
            .find(|n| !self.slots.contains_key(n))
            .ok_or(Errno::MFILE)
    }
    /// Caller supplies authorized, non-append handles; no pathname grant or ambient access.
    pub fn grant_regular(
        &mut self,
        file: File,
        access: Access,
        cloexec: bool,
    ) -> Result<i32, Errno> {
        let n = self.alloc()?;
        let file = Arc::new(Mutex::new(OpenFile::new(file, access)?));
        self.slots.insert(n, Slot { file, cloexec });
        Ok(n)
    }
    pub(crate) fn get(&self, n: i32) -> Result<Arc<Mutex<OpenFile>>, Errno> {
        self.slots
            .get(&n)
            .map(|s| s.file.clone())
            .ok_or(Errno::BADF)
    }
    pub fn close(&mut self, n: i32) -> Result<(), Errno> {
        self.slots.remove(&n).map(|_| ()).ok_or(Errno::BADF)
    }
    pub fn dup(&mut self, n: i32) -> Result<i32, Errno> {
        let file = self.get(n)?;
        let target = self.alloc()?;
        self.slots.insert(
            target,
            Slot {
                file,
                cloexec: false,
            },
        );
        Ok(target)
    }
    pub fn dup_to(&mut self, n: i32, target: i32, flags: Option<u32>) -> Result<i32, Errno> {
        if matches!(flags,Some(v) if v!=0 && v!=0x80000) || (flags.is_some() && n == target) {
            return Err(Errno::INVAL);
        }
        if target < 0 || target >= self.limit {
            return Err(Errno::BADF);
        }
        let file = self.get(n)?;
        if n != target {
            self.slots.insert(
                target,
                Slot {
                    file,
                    cloexec: flags == Some(0x80000),
                },
            );
        }
        Ok(target)
    }
    pub fn close_on_exec(&self, n: i32) -> Result<bool, Errno> {
        self.slots.get(&n).map(|s| s.cloexec).ok_or(Errno::BADF)
    }
}
