//! Trusted host-side profile and script input, not an Android guest filesystem.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::Path,
};

/// Open an ordinary file and validate its actual descriptor size before an
/// allocation. Precheck avoids touching obvious devices, directories and
/// pipes; Linux nonblocking open also avoids a hang if a name becomes a FIFO.
pub fn open_regular(path: &Path, max_size: u64) -> io::Result<(File, usize)> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Retain the previous native host's FILE_SHARE_READ behavior.
        options.share_mode(1);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > max_size || metadata.len() > isize::MAX as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a regular file or exceeds size limit",
        ));
    }
    Ok((file, metadata.len() as usize))
}

/// Fill the caller's exact-size buffer; refuse a file whose length has changed
/// since opening, instead of accepting a truncated prefix. A trusted file
/// should still not be edited while it is being read.
pub fn read_exact_file(mut file: File, destination: &mut [u8]) -> io::Result<()> {
    file.read_exact(destination)?;
    let mut extra = [0];
    loop {
        match file.read(&mut extra) {
            Ok(0) => return Ok(()),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "file grew while reading",
                ))
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}
