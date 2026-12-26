use crate::files::locks::Range;
use std::fs::File;

#[cfg(unix)]
pub(crate) fn record_lock(file: &File, range: Range, query: bool) -> Result<Option<Range>, i32> {
    use std::os::fd::AsRawFd;
    // SAFETY: flock is an integer-only system structure.
    let mut value: libc::flock = unsafe { std::mem::zeroed() };
    value.l_type = range.kind;
    value.l_whence = libc::SEEK_SET as i16;
    value.l_start = range.start as i64;
    value.l_len = range.len() as i64;
    let cmd = if query {
        libc::F_OFD_GETLK
    } else {
        libc::F_OFD_SETLK
    };
    // SAFETY: file and flock remain live until fcntl returns.
    if unsafe { libc::fcntl(file.as_raw_fd(), cmd, &mut value) } < 0 {
        return Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(5));
    }
    let start = value.l_start as u64;
    Ok(
        (query && value.l_type != libc::F_UNLCK as i16).then_some(Range {
            start,
            end: if value.l_len == 0 {
                u64::MAX
            } else {
                start.saturating_add(value.l_len as u64)
            },
            kind: value.l_type,
        }),
    )
}

#[cfg(windows)]
pub(crate) fn record_lock(file: &File, range: Range, query: bool) -> Result<Option<Range>, i32> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{Storage::FileSystem::*, System::IO::OVERLAPPED};
    let handle = file.as_raw_handle();
    let len = range.end - range.start;
    // SAFETY: synchronous file handle, no event, only byte offsets set.
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    ov.Anonymous.Anonymous.Offset = range.start as u32;
    ov.Anonymous.Anonymous.OffsetHigh = (range.start >> 32) as u32;
    let flags = LOCKFILE_FAIL_IMMEDIATELY
        | if range.kind == 1 {
            LOCKFILE_EXCLUSIVE_LOCK
        } else {
            0
        };
    // SAFETY: the handle and OVERLAPPED outlive both synchronous operations.
    unsafe {
        if range.kind != 2
            && LockFileEx(handle, flags, 0, len as u32, (len >> 32) as u32, &mut ov) == 0
        {
            if std::io::Error::last_os_error().raw_os_error() != Some(33) {
                return Err(5);
            }
            return if query { Ok(Some(range)) } else { Err(11) };
        }
        if (range.kind == 2 || query)
            && UnlockFileEx(handle, 0, len as u32, (len >> 32) as u32, &mut ov) == 0
        {
            return Err(5);
        }
    }
    Ok(None)
}

pub(crate) fn volume_type(dir: &cap_std::fs::Dir) -> u64 {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: a successful fstatfs initializes stat for this live descriptor.
        unsafe {
            if libc::fstatfs(dir.as_raw_fd(), stat.as_mut_ptr()) == 0 {
                return stat.assume_init().f_type as u64;
            }
        }
        0
    }
    #[cfg(windows)]
    {
        let _ = dir;
        0x5346544e
    }
}
