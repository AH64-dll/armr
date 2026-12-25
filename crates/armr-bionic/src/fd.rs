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
            33 => return Errno::AGAIN,
            6 => return Errno::BADF,
            8 | 14 => return Errno(12),
            17 => return Errno(18), // ERROR_NOT_SAME_DEVICE -> EXDEV
            19 => return Errno(30),
            39 | 112 => return Errno(28),
            50 => return Errno::NOTSUP,
            80 | 183 => return Errno(17),
            87 => return Errno::INVAL,
            145 => return Errno(39), // Directory not empty
            206 => return Errno(36), // Name too long
            267 => return Errno(20), // Not a directory
            534 => return Errno::OVERFLOW,
            995 => return Errno::INTR,
            _ => {}
        }
    }
    match e.kind() {
        io::ErrorKind::PermissionDenied => Errno::ACCES,
        io::ErrorKind::InvalidInput => Errno::INVAL,
        io::ErrorKind::NotFound => Errno::NOENT,
        io::ErrorKind::NotADirectory => Errno(20),
        io::ErrorKind::IsADirectory => Errno(21),
        io::ErrorKind::Interrupted => Errno::INTR,
        io::ErrorKind::WouldBlock => Errno::AGAIN,
        io::ErrorKind::Unsupported => Errno::NOTSUP,
        _ => Errno::IO,
    }
}
pub(crate) struct OpenFile {
    file: Option<File>,
    access: Access,
    stat_access: Access,
    pos: u64,
    locks: Option<armr_platform::locks::Locks>,
}
impl OpenFile {
    fn new(file: File, access: Access, stat_access: Access, unique: bool) -> Result<Self, Errno> {
        let meta = file.metadata().map_err(map_io)?;
        if !meta.is_file() {
            return Err(Errno::NOTSUP);
        }
        Ok(Self {
            file: Some(file),
            access,
            stat_access,
            pos: 0,
            locks: unique.then(armr_platform::locks::Locks::default),
        })
    }
    fn random() -> Self {
        Self {
            file: None,
            access: Access::Read,
            stat_access: Access::Read,
            pos: 0,
            locks: None,
        }
    }
    pub(crate) fn access(&self) -> Access {
        self.access
    }
    pub(crate) fn is_random(&self) -> bool {
        self.file.is_none()
    }
    pub(crate) fn file_control(&mut self, cmd: i32, wire: &mut [u8; 32]) -> Result<(), Errno> {
        use armr_platform::locks::{Kind, Query, Range};
        let file = self.file.as_ref().ok_or(Errno::INVAL)?;
        let kind = match i16::from_le_bytes(wire[..2].try_into().unwrap()) {
            0 => Kind::Read,
            1 => Kind::Write,
            2 => Kind::Unlock,
            _ => return Err(Errno::INVAL),
        };
        if cmd == 5 && kind == Kind::Unlock {
            return Err(Errno::INVAL);
        }
        if kind == Kind::Read && self.access == Access::Write
            || kind == Kind::Write && self.access == Access::Read
        {
            return Err(Errno::BADF);
        }
        let origin = i16::from_le_bytes(wire[2..4].try_into().unwrap());
        let off = i64::from_le_bytes(wire[8..16].try_into().unwrap());
        let len = i64::from_le_bytes(wire[16..24].try_into().unwrap());
        let base = match origin {
            0 => 0,
            1 => self.pos,
            2 => self
                .file
                .as_ref()
                .ok_or(Errno(29))?
                .metadata()
                .map_err(map_io)?
                .len(),
            _ => return Err(Errno::INVAL),
        };
        let p = i128::from(base) + i128::from(off);
        let (start, end) = match len {
            0 => (p, i128::from(i64::MAX) + 1),
            n if n < 0 => (p + i128::from(n), p),
            n => (p, p + i128::from(n)),
        };
        if start < 0 || end <= start || end > i128::from(i64::MAX) + 1 {
            return Err(Errno::INVAL);
        }
        let range = Range::new(start as u64, end as u64, kind).map_err(map_io)?;
        let locks = self.locks.as_mut().ok_or(Errno::NOTSUP)?;
        if cmd == 5 {
            let query = locks.query(file, range).map_err(map_io)?;
            let (t, pid): (i16, i32) = match query {
                Query::Free => (2, 0),
                Query::Conflict => (1, -1),
            };
            wire[..2].copy_from_slice(&t.to_le_bytes());
            wire[24..28].copy_from_slice(&pid.to_le_bytes());
            Ok(())
        } else if cmd == 6 {
            locks.set(file, range).map_err(map_io)
        } else {
            Err(Errno::INVAL)
        }
    }
    pub(crate) fn stat(&self) -> Result<[u8; 128], Errno> {
        match self.file.as_ref() {
            Some(f) => crate::stat::bytes(f, self.stat_access),
            None => Ok(crate::stat::random_bytes()),
        }
    }
    pub(crate) fn truncate(&self, len: i64) -> Result<(), Errno> {
        if len < 0 {
            return Err(Errno::INVAL);
        }
        if self.access == Access::Read {
            return Err(Errno::BADF);
        }
        self.file
            .as_ref()
            .ok_or(Errno::INVAL)?
            .set_len(len as u64)
            .map_err(map_io)
    }
    pub(crate) fn cursor(&self) -> u64 {
        self.pos
    }
    pub(crate) fn read(&mut self, out: &mut [u8], at: Option<u64>) -> Result<usize, Errno> {
        if self.access == Access::Write {
            return Err(Errno::BADF);
        }
        let file = match self.file.as_ref() {
            Some(f) => f,
            None => {
                if at.is_some() {
                    return Err(Errno(29));
                }
                armr_platform::entropy::fill(out).map_err(map_io)?;
                return Ok(out.len());
            }
        };
        let pos = at.unwrap_or(self.pos);
        check_span(pos, out.len())?;
        let n = armr_platform::positioned::read_at(file, out, pos).map_err(map_io)?;
        if at.is_none() {
            self.pos = pos + n as u64;
        }
        Ok(n)
    }
    /// Snapshot only the requested page-rounded window of an admitted regular
    /// file with positional reads. Never change its shared file cursor. External
    /// file changes are not a coherent shared map; truncation during the read
    /// fails rather than manufacturing additional zero pages.
    pub(crate) fn snapshot(
        &self,
        offset: u64,
        rounded: u64,
        stop: &armr_platform::StopGate,
    ) -> Result<Vec<u8>, Errno> {
        if self.access == Access::Write {
            return Err(Errno::ACCES);
        }
        let file = self.file.as_ref().ok_or(Errno::NOTSUP)?;
        let remaining = file
            .metadata()
            .map_err(map_io)?
            .len()
            .checked_sub(offset)
            .ok_or(Errno::INVAL)?;
        if remaining == 0 || rounded > (remaining.saturating_add(4095) & !4095) {
            // No implementation for wholly beyond-EOF pages (Linux SIGBUS).
            return Err(Errno::INVAL);
        }
        let len = usize::try_from(remaining.min(rounded)).map_err(|_| Errno::OVERFLOW)?;
        check_span(offset, len)?;
        let mut data = Vec::new();
        data.try_reserve_exact(len).map_err(|_| Errno(12))?;
        data.resize(len, 0);
        let mut done = 0;
        while done < len {
            if matches!(
                stop.wait(std::time::Duration::ZERO).map_err(map_io)?,
                armr_platform::Wait::Interrupted(_)
            ) {
                return Err(Errno::INTR);
            }
            let end = (done + 64 * 1024).min(len);
            match armr_platform::positioned::read_at(
                file,
                &mut data[done..end],
                offset + done as u64,
            ) {
                Ok(0) => return Err(Errno::IO),
                Ok(n) => done += n,
                Err(e) => return Err(map_io(e)),
            }
        }
        if matches!(
            stop.wait(std::time::Duration::ZERO).map_err(map_io)?,
            armr_platform::Wait::Interrupted(_)
        ) {
            return Err(Errno::INTR);
        }
        Ok(data)
    }
    pub(crate) fn write(&mut self, bytes: &[u8], at: Option<u64>) -> Result<usize, Errno> {
        if self.access == Access::Read {
            return Err(Errno::BADF);
        }
        let pos = at.unwrap_or(self.pos);
        check_span(pos, bytes.len())?;
        let n =
            armr_platform::positioned::write_at(self.file.as_ref().ok_or(Errno::BADF)?, bytes, pos)
                .map_err(map_io)?;
        if at.is_none() {
            self.pos = pos + n as u64;
        }
        Ok(n)
    }
    pub(crate) fn seek(&mut self, off: i64, whence: i32) -> Result<u64, Errno> {
        if self.is_random() {
            return Err(Errno(29));
        }
        let base = match whence {
            0 => 0,
            1 => self.pos,
            2 => self
                .file
                .as_ref()
                .ok_or(Errno(29))?
                .metadata()
                .map_err(map_io)?
                .len(),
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
        self.file
            .as_ref()
            .ok_or(Errno::INVAL)?
            .sync_all()
            .map_err(map_io)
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
    pub(crate) fn check_available(&self) -> Result<(), Errno> {
        self.alloc().map(|_| ())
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
        self.grant(file, access, access, cloexec, false)
    }
    pub(crate) fn grant_random(&mut self, cloexec: bool) -> Result<i32, Errno> {
        let n = self.alloc()?;
        self.slots.insert(
            n,
            Slot {
                file: Arc::new(Mutex::new(OpenFile::random())),
                cloexec,
            },
        );
        Ok(n)
    }
    pub(crate) fn grant_mounted(
        &mut self,
        file: File,
        access: Access,
        rights: Access,
        cloexec: bool,
    ) -> Result<i32, Errno> {
        self.grant(file, access, rights, cloexec, true)
    }
    pub(crate) fn grant_bound(
        &mut self,
        file: File,
        access: Access,
        rights: Access,
        cloexec: bool,
    ) -> Result<i32, Errno> {
        self.grant(file, access, rights, cloexec, false)
    }
    fn grant(
        &mut self,
        file: File,
        access: Access,
        rights: Access,
        cloexec: bool,
        unique: bool,
    ) -> Result<i32, Errno> {
        let n = self.alloc()?;
        let file = Arc::new(Mutex::new(OpenFile::new(file, access, rights, unique)?));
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
