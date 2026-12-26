//! File system lifetime and native callers. The host owns a single Files
//! instance which outlives every runtime that uses it.
use super::*;
use crate::files::Files;
use std::ffi::CStr;

impl Host {
    pub(crate) fn filesystem(&self) -> Option<&Files> {
        // SAFETY: the host holds the file system for the lifetime of the context.
        unsafe { self.files.as_ref() }
    }
    pub fn stack_top(&self) -> u64 {
        // SAFETY: reads the calling thread's stack bounds, no pointers.
        unsafe { (self.stack_top)() }
    }
    pub fn file_op(&self, op: &str, args: [u64; 4]) -> u64 {
        let result = self
            .filesystem()
            .ok_or(9)
            .and_then(|fs| fs.operation(self, op, args));
        result.unwrap_or_else(|e| {
            self.set_errno(e);
            if matches!(op, "opendir" | "readdir" | "getcwd") {
                0
            } else {
                u64::MAX
            }
        })
    }
    pub fn file_open(&self, path: u64, flags: u64, mode: u64) -> i32 {
        self.file_op("open", [path, flags, mode, 0]) as i32
    }
    pub fn file_close(&self, fd: i32) -> i32 {
        self.file_op("close", [fd as u64, 0, 0, 0]) as i32
    }
    pub fn file_read(&self, fd: i32, to: u64, n: u64) -> i64 {
        self.file_op("read", [fd as u64, to, n, 0]) as i64
    }
    pub fn file_write(&self, fd: i32, from: u64, n: u64) -> i64 {
        self.file_op("write", [fd as u64, from, n, 0]) as i64
    }
    pub fn file_seek(&self, fd: i32, at: i64, origin: i32) -> i64 {
        self.file_op("lseek", [fd as u64, at as u64, origin as u64, 0]) as i64
    }
    pub fn file_retain(&self, fd: i32) -> u64 {
        self.filesystem().map_or(0, |fs| fs.retain(fd))
    }
    pub(crate) fn file_drop(&self, id: u64) {
        if let Some(fs) = self.filesystem() {
            fs.forget(id);
        }
    }
    pub(crate) fn file_writable(&self, id: u64) -> bool {
        self.filesystem().is_some_and(|fs| fs.writable(id))
    }
    pub(crate) fn file_pread(&self, id: u64, to: u64, n: u64, offset: u64) -> i64 {
        self.filesystem()
            .and_then(|fs| fs.positioned(self, id, to, n, offset, false).ok())
            .map_or(-1, |n| n as i64)
    }
    pub(crate) fn file_pwrite(&self, id: u64, from: u64, n: u64, offset: u64) -> i64 {
        self.filesystem()
            .and_then(|fs| fs.positioned(self, id, from, n, offset, true).ok())
            .map_or(-1, |n| n as i64)
    }
    pub(crate) fn release_file_locks(&self) -> bool {
        let Some(fs) = self.filesystem() else {
            return true;
        };
        let Ok((records, locks)) = fs.release_locks() else {
            return false;
        };
        if locks != 0 {
            crate::log(&format!(
                "ISOMR_BIONIC_PROCESS_EXIT_FILE_LOCKS records={records} released={locks}"
            ));
        }
        true
    }
}

#[no_mangle]
pub extern "C" fn armr_files_create(transfer: u64, path: u64) -> *mut Files {
    catch_unwind(|| Box::into_raw(Box::new(Files::new(transfer, path))))
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// Files is exclusively held during configuration. Strings are terminated UTF-8.
#[no_mangle]
pub unsafe extern "C" fn armr_files_mount(
    files: *mut Files,
    prefix: *const c_char,
    root: *const c_char,
    writable: c_int,
) -> c_int {
    // SAFETY: configuration only, borrow the host strings for this call.
    unsafe {
        catch_unwind(AssertUnwindSafe(|| {
            let Some(fs) = files.as_mut() else {
                return 0;
            };
            let Ok(prefix) = CStr::from_ptr(prefix).to_str() else {
                return 0;
            };
            if root.is_null() {
                return fs.configure(prefix).into();
            }
            let Ok(root) = CStr::from_ptr(root).to_str() else {
                return 0;
            };
            fs.mount(prefix, std::path::Path::new(root), writable != 0);
            1
        }))
        .unwrap_or(0)
    }
}

/// # Safety
/// The handle came from create and has no more users.
#[no_mangle]
pub unsafe extern "C" fn armr_files_destroy(files: *mut Files) {
    if !files.is_null() {
        // SAFETY: the host relinquishes its unique ownership.
        let _ = catch_unwind(AssertUnwindSafe(|| drop(unsafe { Box::from_raw(files) })));
    }
}

/// # Safety
/// The host and file system are live and op names a terminated static string.
#[no_mangle]
pub unsafe extern "C" fn armr_files_call(
    host: *const Host,
    op: *const c_char,
    a: u64,
    b: u64,
    c: u64,
    d: u64,
) -> u64 {
    // SAFETY: the host and name are valid for the duration of the call.
    unsafe {
        catch_unwind(AssertUnwindSafe(|| {
            let host = &*host;
            let op = CStr::from_ptr(op).to_str().unwrap_or_default();
            host.file_op(op, [a, b, c, d])
        }))
        .unwrap_or(u64::MAX)
    }
}

/// # Safety
/// Files is live. When requested, cleanup holds two writable size_t fields.
#[no_mangle]
pub unsafe extern "C" fn armr_files_info(
    files: *const Files,
    which: u32,
    cleanup: *mut usize,
) -> u64 {
    // SAFETY: the caller supplies a live file system and output pair.
    unsafe {
        catch_unwind(AssertUnwindSafe(|| {
            let Some(fs) = files.as_ref() else {
                return 0;
            };
            if cleanup.is_null() {
                return fs.count(which);
            }
            let Ok((records, locks)) = fs.release_locks() else {
                return 0;
            };
            *cleanup = records;
            *cleanup.add(1) = locks;
            1
        }))
        .unwrap_or(0)
    }
}

impl Host {
    pub(crate) fn immutable_view(
        &self,
        _id: u64,
        _address: u64,
        _size: u64,
        _offset: u64,
    ) -> Option<u64> {
        #[cfg(target_os = "linux")]
        {
            self.filesystem()?
                .immutable_view(self, _id, _address, _size, _offset)
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn map_private_file(
        &self,
        address: u64,
        bytes: u64,
        offset: u64,
        file: &std::fs::File,
    ) -> bool {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor stays open during the synchronous call.
        // The heap validates and locks the guest reservation before replacing pages.
        unsafe {
            (self.map_private_file)(self.context, address, bytes, offset, file.as_raw_fd()) != 0
        }
    }
}
