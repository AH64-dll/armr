//! Host thread calls. The attachment table pins the native thread ID for
//! the duration of each scheduling operation.
#[cfg(unix)]
pub use linux::*;
#[cfg(unix)]
mod linux {
    use std::{io, mem};
    pub type Name = Vec<u8>;
    pub fn current() -> u32 {
        // SAFETY: no arguments.
        unsafe { libc::gettid() as u32 }
    }
    pub fn name() -> io::Result<Name> {
        let mut b = vec![0; 64];
        // SAFETY: writable buffer, current live thread.
        let rc = unsafe {
            libc::pthread_getname_np(libc::pthread_self(), b.as_mut_ptr().cast(), b.len())
        };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc));
        }
        Ok(b)
    }
    pub fn encode(s: &str) -> Name {
        let mut n = s.len().min(15);
        while !s.is_char_boundary(n) {
            n -= 1
        }
        let mut bytes = s.as_bytes()[..n].to_vec();
        bytes.push(0);
        bytes
    }
    pub fn rename(s: &Name) -> io::Result<()> {
        let s = std::ffi::CStr::from_bytes_until_nul(s).map_err(|_| io::ErrorKind::InvalidInput)?;
        // SAFETY: terminated name, live thread.
        let rc = unsafe { libc::pthread_setname_np(libc::pthread_self(), s.as_ptr()) };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc));
        }
        Ok(())
    }
    pub fn priority(id: u32, nice: i32) -> io::Result<()> {
        // SAFETY: scalar arguments.
        if unsafe { libc::setpriority(libc::PRIO_PROCESS, id, nice) } != 0 {
            let e = io::Error::last_os_error();
            if !matches!(e.raw_os_error(), Some(libc::EPERM | libc::EACCES)) {
                return Err(e);
            }
        }
        Ok(())
    }
    pub fn affinity(id: u32, new: Option<u64>) -> io::Result<u64> {
        // SAFETY: initialized cpu sets, indices below CPU_SETSIZE, sizes match.
        unsafe {
            let mut set: libc::cpu_set_t = mem::zeroed();
            let size = mem::size_of_val(&set);
            if libc::sched_getaffinity(id as i32, size, &mut set) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut old = 0;
            for i in 0..64 {
                if libc::CPU_ISSET(i, &set) {
                    old |= 1 << i
                }
            }
            if let Some(mask) = new {
                libc::CPU_ZERO(&mut set);
                for i in 0..64 {
                    if mask & (1 << i) != 0 {
                        libc::CPU_SET(i, &mut set)
                    }
                }
                if libc::sched_setaffinity(id as i32, size, &set) != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(old)
        }
    }
}
#[cfg(windows)]
pub use win::*;
#[cfg(windows)]
mod win {
    use std::io;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree, HANDLE},
        System::{SystemInformation::GROUP_AFFINITY, Threading::*},
    };
    pub type Name = Vec<u16>;
    pub fn current() -> u32 {
        // SAFETY: no arguments.
        unsafe { GetCurrentThreadId() }
    }
    pub fn name() -> io::Result<Name> {
        // SAFETY: successful GetThreadDescription returns a terminated string
        // allocated with LocalAlloc. Copy it before freeing it once.
        unsafe {
            let mut ptr = std::ptr::null_mut();
            let hr = GetThreadDescription(GetCurrentThread(), &mut ptr);
            if hr < 0 {
                return Err(io::Error::from_raw_os_error(hr));
            }
            if ptr.is_null() {
                return Ok(vec![0]);
            }
            let mut n = 0;
            while *ptr.add(n) != 0 {
                n += 1
            }
            let copy = std::slice::from_raw_parts(ptr, n + 1).to_vec();
            LocalFree(ptr.cast());
            Ok(copy)
        }
    }
    pub fn encode(s: &str) -> Name {
        s.encode_utf16().chain([0]).collect()
    }
    pub fn rename(s: &Name) -> io::Result<()> {
        if s.last() != Some(&0) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // SAFETY: terminated name, current live thread.
        let hr = unsafe { SetThreadDescription(GetCurrentThread(), s.as_ptr()) };
        if hr < 0 {
            return Err(io::Error::from_raw_os_error(hr));
        }
        Ok(())
    }
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: unique handle from OpenThread.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    fn open(id: u32, flags: u32) -> io::Result<Handle> {
        // SAFETY: scalar arguments.
        let h = unsafe { OpenThread(flags, 0, id) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Handle(h))
    }
    pub fn priority(id: u32, nice: i32) -> io::Result<()> {
        let level = match nice {
            ..=-8 => THREAD_PRIORITY_HIGHEST,
            -7..=-1 => THREAD_PRIORITY_ABOVE_NORMAL,
            0 => THREAD_PRIORITY_NORMAL,
            1..=9 => THREAD_PRIORITY_BELOW_NORMAL,
            _ => THREAD_PRIORITY_LOWEST,
        };
        let h = open(id, THREAD_SET_INFORMATION)?;
        // SAFETY: live handle with SET_INFORMATION access.
        if unsafe { SetThreadPriority(h.0, level) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub fn affinity(id: u32, new: Option<u64>) -> io::Result<u64> {
        if let Some(mask) = new {
            let h = open(id, THREAD_QUERY_INFORMATION | THREAD_SET_INFORMATION)?;
            // SAFETY: live handle with both required rights.
            let old = unsafe { SetThreadAffinityMask(h.0, mask as usize) };
            if old == 0 {
                return Err(io::Error::last_os_error());
            }
            return Ok(old as u64);
        }
        let h = open(id, THREAD_QUERY_INFORMATION)?;
        let mut group = GROUP_AFFINITY::default();
        // SAFETY: live handle, writable group.
        if unsafe { GetThreadGroupAffinity(h.0, &mut group) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(group.Mask as u64)
    }
}
