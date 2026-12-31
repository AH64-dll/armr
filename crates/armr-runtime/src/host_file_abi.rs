//! C adapter for reading a trusted native-side file into the host's own buffer.
use super::guarded;
use armr_platform::host_files::{open_regular, read_exact_file};
use std::{
    ffi::{c_char, c_int, c_void, CStr},
    path::Path,
};
type Allocate = unsafe extern "C" fn(*mut c_void, usize, *mut *mut u8) -> c_int;

#[no_mangle]
unsafe extern "C" fn armr_host_read_whole_file_v1(
    path: *const c_char,
    limit: u64,
    allocate: Option<Allocate>,
    out: *mut c_void,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: native caller supplies a terminated path and an error buffer.
    // The callback initializes a writable buffer of exactly the requested size
    // and retains ownership for the duration of this synchronous call.
    unsafe {
        guarded(error, capacity, || {
            if path.is_null() || out.is_null() {
                return Err("missing native file input".into());
            }
            let allocate = allocate.ok_or("missing file output callback")?;
            let path = CStr::from_ptr(path)
                .to_str()
                .map_err(|_| "invalid UTF-8 file path")?;
            let (file, size) = open_regular(Path::new(path), limit).map_err(|e| e.to_string())?;
            let mut data = std::ptr::null_mut();
            if allocate(out, size, &mut data) == 0 {
                return Err("cannot allocate file buffer".into());
            }
            let bytes = if size == 0 {
                &mut []
            } else {
                if data.is_null() {
                    return Err("missing file buffer".into());
                }
                std::slice::from_raw_parts_mut(data, size)
            };
            read_exact_file(file, bytes).map_err(|e| e.to_string())
        })
    }
}
