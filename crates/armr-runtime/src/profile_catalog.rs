//! Bounded host-side discovery for the selected, trusted extracted APK.
//! This only names potential native siblings. The existing checked ELF loader
//! still validates and resolves every admitted module/dependency before use.
use armr_platform::contained::{Access, Directory, Open};
use cap_std::{ambient_authority, fs::Dir};
use std::{
    io::{self, Read},
    path::Path,
};

const LIBRARY_DIR: &[&[u8]] = &[b"lib", b"arm64-v8a"];
const MAX_DIRECTORY_ENTRIES: usize = 4096;
const MAX_LIBRARY_BYTES: u64 = 1 << 30;

pub(super) fn sibling_catalog(payload: &Path) -> io::Result<Vec<String>> {
    let root =
        Directory::new(Dir::open_ambient_dir(payload, ambient_authority())?.into_std_file())?;
    let entries = match root.entries(LIBRARY_DIR, MAX_DIRECTORY_ENTRIES) {
        Ok(entries) => entries,
        // A custom native profile may deliberately use a different root path.
        // No implicit sibling directory exists in that case.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut names = Vec::new();
    for entry in entries {
        // Never open a named pipe, device, symlink or directory to inspect it.
        // Directory::open also verifies the resulting descriptor if an entry
        // changes during discovery. A private imported payload is required.
        if !matches!(entry.kind, 0 | 8) {
            continue;
        }
        let Ok(name) = String::from_utf8(entry.name) else {
            continue;
        };
        if !name.ends_with(".so") {
            continue;
        }
        // Preserve the existing optional-plugin discovery exclusions. Actual
        // dependencies of the selected root still follow the ELF loader.
        if ["crashlytics", "applovin", "tapjoy", "gluads"]
            .iter()
            .any(|part| name.contains(part))
        {
            continue;
        }
        let mut file = match root.open(
            &[b"lib", b"arm64-v8a", name.as_bytes()],
            Open {
                access: Access::Read,
                create: false,
                exclusive: false,
                truncate: false,
                mode: 0,
            },
        ) {
            Ok(file) => file,
            // No optional catalog entry for a name we cannot safely open.
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::PermissionDenied
                        | io::ErrorKind::Unsupported
                        | io::ErrorKind::NotFound
                ) =>
            {
                continue
            }
            Err(e) => return Err(e),
        };
        let mut header = [0_u8; 20];
        match file.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => continue,
            Err(e) => return Err(e),
        }
        // Don't nominate arbitrary files with only an ELF magic prefix,
        // host x86-64 libraries, or encrypted assets. This is an architecture
        // filter, not an authentication or substitute for actual ELF preflight.
        if header[..7] != *b"\x7fELF\x02\x01\x01"
            || u16::from_le_bytes([header[16], header[17]]) != 3
            || u16::from_le_bytes([header[18], header[19]]) != 183
        {
            continue;
        }
        if file.metadata()?.len() > MAX_LIBRARY_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("native sibling {name} exceeds ELF size limit"),
            ));
        }
        names.push(name);
    }
    names.sort_unstable();
    Ok(names)
}
