//! Minimal universal APK-set import. No device matching or arbitrary split merging.
use crate::{
    archive::{parse_archive, ArchiveKind, InspectionLimits},
    stage::extract,
};
use armr_types::{ArmrError, ErrorKind, Result};
use std::{
    fs::{File, OpenOptions},
    io::{sink, Write},
    path::Path,
};

const INNER_LIMIT: u64 = 1024 * 1024 * 1024;
const TOC_LIMIT: u64 = 4 * 1024 * 1024;

fn unsupported() -> ArmrError {
    ArmrError::new(
        ErrorKind::Unsupported,
        "NativeActivity APK sets must contain only toc.pb and one root universal.apk; device-specific and feature split selection are not supported",
    )
}

/// Unwrap one already-target-independent APK into a fresh file in a caller-owned
/// transaction. Check both entries' ZIP lengths/CRC, but do not interpret the
/// TOC or authenticate the source. The caller must inspect the inner manifest,
/// package identity, code and libraries exactly as for a direct APK.
pub fn stage_universal_apk(source: &Path, destination: &Path) -> Result<()> {
    let mut file = File::open(source)?;
    let (info, entries) = parse_archive(
        &mut file,
        InspectionLimits {
            max_entries: 2,
            max_central_bytes: 4096,
            max_advertised_unpacked_bytes: INNER_LIMIT + TOC_LIMIT,
        },
    )?;
    if info.kind != ArchiveKind::SplitBundle || info.entries != 2 || entries.len() != 2 {
        return Err(unsupported());
    }
    let toc = entries
        .iter()
        .find(|e| e.name == "toc.pb")
        .ok_or_else(unsupported)?;
    let inner = entries
        .iter()
        .find(|e| e.name == "universal.apk")
        .ok_or_else(unsupported)?;
    if !(1..=TOC_LIMIT).contains(&toc.plain) || !(1..=INNER_LIMIT).contains(&inner.plain) {
        return Err(ArmrError::new(
            ErrorKind::InvalidInput,
            "Empty or oversized universal APK-set member",
        ));
    }
    extract(&mut file, toc, &mut sink())?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(destination)?;
    extract(&mut file, inner, &mut out)?;
    out.flush()?;
    Ok(())
}
