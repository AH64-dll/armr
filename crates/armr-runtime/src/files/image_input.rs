//! Bounded image input from a readable, mounted regular file. Never interpret
//! a guest FD as a native file handle or ask for a host filesystem path.
use super::{lock, Files};
use std::io::{Read, Seek, SeekFrom};
pub(crate) enum TailError {
    BadFile,
    Seek,
    TooLarge,
    Memory,
    Incomplete,
}
impl Files {
    pub(crate) fn read_image_tail(&self, fd: i32, max: usize) -> Result<Vec<u8>, TailError> {
        let r = self.record(fd).map_err(|_| TailError::BadFile)?;
        let o = lock(&r);
        if !o.read || o.mount.is_none() {
            return Err(TailError::BadFile);
        }
        let mut f = o.disk().map_err(|_| TailError::BadFile)?;
        let meta = f.metadata().map_err(|_| TailError::BadFile)?;
        if !meta.is_file() {
            return Err(TailError::BadFile);
        }
        let at = f.stream_position().map_err(|_| TailError::Seek)?;
        let len = meta.len().saturating_sub(at);
        let n = usize::try_from(len)
            .ok()
            .filter(|n| *n <= max)
            .ok_or(TailError::TooLarge)?;
        let mut data = Vec::new();
        data.try_reserve_exact(n).map_err(|_| TailError::Memory)?;
        data.resize(n, 0);
        // All guest aliases for this open file description share this lock.
        let result = f.read_exact(&mut data);
        f.seek(SeekFrom::Start(at)).map_err(|_| TailError::Seek)?;
        result.map_err(|_| TailError::Incomplete)?;
        Ok(data)
    }
}
