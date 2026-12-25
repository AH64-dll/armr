//! OS randomness for first-party runtime guards. No fallback PRNG.
use std::io;

#[cfg(target_os = "linux")]
pub fn fill(bytes: &mut [u8]) -> io::Result<()> {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")?.read_exact(bytes)
}
#[cfg(windows)]
pub fn fill(bytes: &mut [u8]) -> io::Result<()> {
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(
            algorithm: *mut std::ffi::c_void,
            buf: *mut u8,
            len: u32,
            flags: u32,
        ) -> i32;
    }
    for chunk in bytes.chunks_mut(u32::MAX as usize) {
        // SAFETY: null algorithm with BCRYPT_USE_SYSTEM_PREFERRED_RNG requests
        // the OS default. The mutable byte slice is live for the synchronous call.
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                2,
            )
        };
        if status < 0 {
            return Err(io::Error::other(format!(
                "BCryptGenRandom status {status:#x}"
            )));
        }
    }
    Ok(())
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn fill(_: &mut [u8]) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
