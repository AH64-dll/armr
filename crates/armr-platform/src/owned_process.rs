//! Inspect only a specific CLI-recorded process; never enumerate other tasks.
//! The executable path and OS start stamp must both match before shutdown.
use std::{io, path::PathBuf};
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub image: PathBuf,
    pub start: u64,
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::{
        fs,
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
    };
    pub fn inspect(pid: u32) -> io::Result<Option<Identity>> {
        let read = || -> io::Result<Identity> {
            let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
            let start = stat
                .rsplit_once(") ")
                .and_then(|(_, fields)| fields.split_ascii_whitespace().nth(19))
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "invalid process start stamp")
                })?;
            let image = fs::read_link(format!("/proc/{pid}/exe"))?;
            Ok(Identity { image, start })
        };
        match read() {
            Ok(identity) => Ok(Some(identity)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub fn signal(pid: u32, expected: &Identity, force: bool) -> io::Result<()> {
        // SAFETY: Linux returns a kernel-owned fd or -1. Never fall back to
        // kill(pid), since that can affect a different process after PID reuse.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
        if fd < 0 {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(libc::ESRCH) {
                Ok(())
            } else {
                Err(e)
            };
        }
        // SAFETY: this fresh successful syscall transferred ownership to us.
        let handle = unsafe { OwnedFd::from_raw_fd(fd as i32) };
        if inspect(pid)?.as_ref() != Some(expected) {
            return Err(io::Error::other(
                "tracked process identity changed; no signal sent",
            ));
        }
        let signum = if force { libc::SIGKILL } else { libc::SIGTERM };
        // SAFETY: retained fd fixes the process identity even after exit;
        // siginfo is allowed to be null. Only its own registered host is signalled.
        if unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                handle.as_raw_fd(),
                signum,
                std::ptr::null::<libc::siginfo_t>(),
                0u32,
            )
        } < 0
        {
            let e = io::Error::last_os_error();
            if e.raw_os_error() != Some(libc::ESRCH) {
                return Err(e);
            }
        }
        Ok(())
    }
}
#[cfg(windows)]
mod platform {
    use super::*;
    use std::{
        ffi::OsString,
        os::windows::{
            ffi::OsStringExt,
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
        },
    };
    use windows_sys::Win32::{
        Foundation::{
            ERROR_INVALID_PARAMETER, FILETIME, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        System::Threading::{
            GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
            WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        },
        UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE},
    };
    fn open(pid: u32, terminate: bool) -> io::Result<Option<OwnedHandle>> {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION
            | PROCESS_SYNCHRONIZE
            | if terminate { PROCESS_TERMINATE } else { 0 };
        // SAFETY: a single recorded PID, minimum rights, non-inheritable handle.
        let h = unsafe { OpenProcess(rights, 0, pid) };
        if h.is_null() {
            let e = io::Error::last_os_error();
            return if e.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
                Ok(None)
            } else {
                Err(e)
            };
        }
        // SAFETY: OpenProcess transferred one handle to the caller.
        Ok(Some(unsafe { OwnedHandle::from_raw_handle(h) }))
    }
    fn identity(handle: &OwnedHandle) -> io::Result<Option<Identity>> {
        let (mut c, mut e, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let mut path = vec![0u16; 32768];
        let mut n = path.len() as u32;
        let h = handle.as_raw_handle();
        // A running process has no defined exit FILETIME. Check the process
        // object itself, with no timeout, instead of inferring liveness from it.
        // SAFETY: the retained handle was opened with PROCESS_SYNCHRONIZE.
        match unsafe { WaitForSingleObject(h, 0) } {
            WAIT_OBJECT_0 => return Ok(None),
            WAIT_TIMEOUT => {}
            _ => return Err(io::Error::last_os_error()),
        }
        // SAFETY: buffers live for the call, all output pointers valid, h is owned.
        if unsafe { GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: n initially denotes the provided buffer length in UTF-16 units.
        if unsafe { QueryFullProcessImageNameW(h, 0, path.as_mut_ptr(), &mut n) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let image =
            std::path::Path::new(&OsString::from_wide(&path[..n as usize])).canonicalize()?;
        Ok(Some(Identity {
            image,
            start: (u64::from(c.dwHighDateTime) << 32) | u64::from(c.dwLowDateTime),
        }))
    }
    pub fn inspect(pid: u32) -> io::Result<Option<Identity>> {
        match open(pid, false)? {
            Some(h) => identity(&h),
            None => Ok(None),
        }
    }
    unsafe extern "system" fn close_own_window(window: HWND, arg: LPARAM) -> i32 {
        let mut owner = 0;
        // SAFETY: EnumWindows supplies a window handle; no process handle is opened.
        unsafe {
            GetWindowThreadProcessId(window, &mut owner);
        }
        if owner == arg as u32 {
            // SAFETY: a normal close request, restricted to the verified recorded child.
            unsafe {
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
        }
        1
    }
    pub fn signal(pid: u32, expected: &Identity, force: bool) -> io::Result<()> {
        let Some(handle) = open(pid, force)? else {
            return Ok(());
        };
        match identity(&handle)? {
            None => return Ok(()),
            Some(id) if &id == expected => {}
            _ => {
                return Err(io::Error::other(
                    "tracked process identity changed; no signal sent",
                ))
            }
        };
        if force {
            // SAFETY: terminate the very handle whose image and start time were checked.
            if unsafe { TerminateProcess(handle.as_raw_handle(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
        } else {
            // SAFETY: normal close requests only, while the verified process handle is kept live.
            unsafe {
                EnumWindows(Some(close_own_window), pid as LPARAM);
            }
        }
        Ok(())
    }
}
#[cfg(not(any(target_os = "linux", windows)))]
mod platform {
    use super::*;
    pub fn inspect(_: u32) -> io::Result<Option<Identity>> {
        Err(io::Error::other(
            "process identity unsupported on this host",
        ))
    }
    pub fn signal(_: u32, _: &Identity, _: bool) -> io::Result<()> {
        Err(io::Error::other("process control unsupported on this host"))
    }
}
pub use platform::{inspect, signal};

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use super::*;
    use std::{
        process::{Command, Stdio},
        time::Duration,
    };
    #[test]
    #[ignore = "spawned only by process identity regression"]
    fn waiting_child() {
        std::thread::sleep(Duration::from_secs(12));
    }
    struct Fixture(std::process::Child);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    #[test]
    fn wrong_image_or_birth_never_controls_our_fixture() {
        let mut child = Fixture(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "--ignored",
                    "owned_process::tests::waiting_child",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let result = (|| -> io::Result<()> {
            let expected =
                inspect(child.0.id())?.ok_or_else(|| io::Error::other("fixture exited"))?;
            let mut wrong = expected.clone();
            wrong.start = wrong.start.wrapping_add(1);
            assert!(signal(child.0.id(), &wrong, false).is_err());
            assert!(child.0.try_wait()?.is_none());
            wrong = expected;
            wrong.image.set_file_name("not-this-armr-host");
            assert!(signal(child.0.id(), &wrong, true).is_err());
            assert!(child.0.try_wait()?.is_none());
            Ok(())
        })();
        // Never touch any process other than this freshly created test fixture.
        drop(child);
        result.unwrap();
    }
}
