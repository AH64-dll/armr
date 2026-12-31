//! Narrow launch admission for a private, extracted NativeActivity APK.
//! Metadata, ELF headers and path containment are not signature verification,
//! complete ELF linking, arbitrary Java execution or OS sandboxing.
use crate::{parse_binary_manifest, NativeActivityRoute};
use armr_platform::contained::{Access, Directory, Open};
use armr_types::{ArmrError, ErrorKind, Result};
use cap_std::{ambient_authority, fs::Dir};
use std::{io::Read, path::Path};

pub(crate) const MANIFEST_CAP: u64 = 8 * 1024 * 1024;
const LIBRARY_CAP: u64 = 1 << 30;
const OPEN_READ: Open = Open {
    access: Access::Read,
    create: false,
    exclusive: false,
    truncate: false,
    mode: 0,
};

// Standard root classes*.dex plus other root DEX names are refused for this
// deliberately native-only route. An APK inside assets is never launched.
pub(crate) fn root_dex_candidate(name: &str) -> bool {
    !name.contains('/')
        && name
            .as_bytes()
            .get(name.len().saturating_sub(4)..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(b".dex"))
}

/// The same admission runs after import staging and before native host
/// startup. Use one retained private payload directory and checked regular
/// file opens, refusing symlink/reparse traversal into unrelated host data.
pub fn validate_native_activity_payload(
    payload: &Path,
    package: &str,
    root_library: &str,
) -> Result<NativeActivityRoute> {
    let root =
        Directory::new(Dir::open_ambient_dir(payload, ambient_authority())?.into_std_file())?;
    for entry in root.entries(&[], 4096)? {
        let name = std::str::from_utf8(&entry.name)
            .map_err(|_| ArmrError::new(ErrorKind::InvalidInput, "non-UTF-8 root payload entry"))?;
        if root_dex_candidate(name) {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                "NativeActivity route refuses root DEX; managed Android runtime required",
            ));
        }
    }
    let mut manifest = root.open(&[b"AndroidManifest.xml"], OPEN_READ)?;
    let len = manifest.metadata()?.len();
    if len > MANIFEST_CAP {
        return Err(ArmrError::new(
            ErrorKind::InvalidInput,
            "NativeActivity manifest exceeds limit",
        ));
    }
    let mut bytes = Vec::with_capacity(len as usize);
    (&mut manifest)
        .take(MANIFEST_CAP + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != len {
        return Err(ArmrError::new(
            ErrorKind::InvalidInput,
            "NativeActivity manifest changed during read",
        ));
    }
    let mut info = parse_binary_manifest(&bytes)?;
    if info.has_native_route_resources() {
        let mut f = root.open(&[b"resources.arsc"], OPEN_READ)?;
        let len = f.metadata()?.len();
        if len > crate::MAX_RESOURCE_TABLE as u64 {
            return Err(ArmrError::new(
                ErrorKind::InvalidInput,
                "NativeActivity resource table exceeds limit",
            ));
        }
        let mut data = Vec::new();
        (&mut f).take(len + 1).read_to_end(&mut data)?;
        if data.len() as u64 != len {
            return Err(ArmrError::new(
                ErrorKind::InvalidInput,
                "NativeActivity resource table changed during read",
            ));
        }
        let table = crate::parse_package_resources(&data, &info.package)?;
        info.resolve_resource_metadata(&table);
    }
    let route = info.native_activity_route()?;
    route.match_profile(package, root_library)?;
    let parts: Vec<_> = route.root_library.split('/').map(str::as_bytes).collect();
    let mut library = root.open(&parts, OPEN_READ)?;
    let len = library.metadata()?.len();
    if !(64..=LIBRARY_CAP).contains(&len) {
        return Err(ArmrError::new(
            ErrorKind::InvalidInput,
            "NativeActivity ELF size outside supported bound",
        ));
    }
    let mut elf = [0_u8; 64];
    library.read_exact(&mut elf)?;
    if &elf[..4] != b"\x7fELF"
        || elf[4..7] != [2, 1, 1]
        || u16::from_le_bytes([elf[16], elf[17]]) != 3
        || u16::from_le_bytes([elf[18], elf[19]]) != 183
        || u32::from_le_bytes(elf[20..24].try_into().unwrap()) != 1
        || u16::from_le_bytes([elf[52], elf[53]]) != 64
    {
        return Err(ArmrError::new(
            ErrorKind::InvalidInput,
            "NativeActivity requires an AArch64 little-endian ELF64 shared library",
        ));
    }
    Ok(route)
}
