//! The standalone CLI must return independently of the game it detaches.
use std::{io, os::windows::io::AsRawHandle};
use windows_sys::Win32::{
    Foundation::{
        GetHandleInformation, SetHandleInformation, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
    },
    Storage::FileSystem::{GetFileType, FILE_TYPE_PIPE},
};

/// Only the short-lived CLI calls this for a detached launch; never an
/// embedder or foreground session. Windows can inherit extra handles besides
/// the explicit game logs passed as STARTF_USESTDHANDLES. If a shell/GUI
/// captures the CLI via pipes, an inherited writer keeps its reader waiting
/// for EOF until the *game* exits, even though the CLI has already returned.
pub fn prepare_detached_cli_pipes() -> io::Result<()> {
    for handle in [
        io::stdin().as_raw_handle(),
        io::stdout().as_raw_handle(),
        io::stderr().as_raw_handle(),
    ] {
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            continue;
        }
        // SAFETY: these are borrowed standard streams of this CLI. Do not
        // close them; only remove inheritance on its own pipe handles.
        if unsafe { GetFileType(handle) } != FILE_TYPE_PIPE {
            continue;
        }
        let mut flags = 0;
        // SAFETY: the current process owns the handle and flags is writable.
        if unsafe { GetHandleInformation(handle, &mut flags) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: only the inheritance bit changes; the CLI can still write
        // its normal result. Rust separately supplies the child's log handles.
        if flags & HANDLE_FLAG_INHERIT != 0
            && unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
