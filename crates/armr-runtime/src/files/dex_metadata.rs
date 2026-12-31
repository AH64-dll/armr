//! DEX declaration metadata comes only from the selected package's exact,
//! read-only mounted payload. No ambient path or nested archive is consulted.
use super::*;
use armr_package::{
    is_dex_file_name, parse_binary_manifest, parse_dex_metadata, DexMetadata, DEX_METADATA_FILES,
    DEX_METADATA_FILE_CAP, DEX_METADATA_TOTAL_CAP,
};
use armr_platform::contained::{Access, Directory, Open};

const READ: Open = Open {
    access: Access::Read,
    create: false,
    exclusive: false,
    truncate: false,
    mode: 0,
};
fn read(root: &Directory, name: &[u8], cap: usize) -> std::result::Result<Vec<u8>, &'static str> {
    let mut file = root
        .open(&[name], READ)
        .map_err(|_| "unreadable checked package entry")?;
    let size = file
        .metadata()
        .map_err(|_| "cannot inspect checked package entry")?
        .len();
    if size > cap as u64 {
        return Err("DEX package metadata exceeds size budget");
    }
    let mut data = Vec::with_capacity(size as usize);
    (&mut file)
        .take(cap as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "cannot read checked package entry")?;
    if data.len() as u64 != size {
        return Err("checked package entry changed during read");
    }
    Ok(data)
}
impl Files {
    pub(crate) fn package_dex_metadata(
        &self,
        package: &str,
    ) -> std::result::Result<DexMetadata, &'static str> {
        let mut matching = self.mounts.iter().filter(|m| m.prefix == "/app");
        let mount = matching
            .next()
            .filter(|m| !m.writable)
            .ok_or("no exact read-only package mount")?;
        if matching.next().is_some() {
            return Err("ambiguous package mount");
        }
        for mount in &self.mounts {
            if let Some(path) = mount.prefix.strip_prefix("/app/") {
                if path == "AndroidManifest.xml" || is_dex_file_name(path) {
                    return Err("overridden package metadata mount");
                }
            }
        }
        let root = Directory::new(
            mount
                .dir
                .try_clone()
                .map_err(|_| "cannot retain package mount")?
                .into_std_file(),
        )
        .map_err(|_| "cannot retain package mount")?;
        let manifest =
            parse_binary_manifest(&read(&root, b"AndroidManifest.xml", 8 * 1024 * 1024)?)
                .map_err(|_| "invalid base package manifest")?;
        if manifest.package != package {
            return Err("DEX manifest does not match selected package");
        }
        if !manifest.has_code {
            return Ok(DexMetadata::default());
        }
        let mut entries = BTreeMap::new();
        for entry in root
            .entries(&[], 4096)
            .map_err(|_| "cannot enumerate base package")?
        {
            let Ok(name) = std::str::from_utf8(&entry.name) else {
                continue;
            };
            if !is_dex_file_name(name) {
                continue;
            }
            let index = if name == "classes.dex" {
                1
            } else {
                name.strip_prefix("classes")
                    .and_then(|n| n.strip_suffix(".dex"))
                    .and_then(|n| n.parse::<u32>().ok())
                    .ok_or("invalid canonical DEX entry")?
            };
            if entries.insert(index, entry.name).is_some() || entries.len() > DEX_METADATA_FILES {
                return Err("ambiguous/excessive canonical DEX entries");
            }
        }
        let mut metadata = DexMetadata::default();
        let mut remaining = DEX_METADATA_TOTAL_CAP;
        for (i, (index, name)) in entries.into_iter().enumerate() {
            if index != i as u32 + 1 {
                return Err("non-contiguous canonical base DEX entries");
            }
            let bytes = read(&root, &name, remaining.min(DEX_METADATA_FILE_CAP))?;
            remaining -= bytes.len();
            let entry = parse_dex_metadata(&bytes)
                .map_err(|_| "unsupported or malformed DEX declaration metadata")?;
            metadata
                .merge(entry)
                .map_err(|_| "ambiguous or excessive package DEX declarations")?;
        }
        metadata
            .validate_hierarchy()
            .map_err(|_| "inconsistent package DEX hierarchy")?;
        Ok(metadata)
    }
}
