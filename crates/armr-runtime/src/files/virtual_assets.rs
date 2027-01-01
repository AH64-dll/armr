//! Read-only virtual APK assets backed by numbered package files.
use super::*;
use armr_package::{
    VirtualAssetEntry, VirtualAssetIndex, VIRTUAL_ASSET_DATA_NAME, VIRTUAL_ASSET_INDEX_NAME,
};
use armr_platform::contained::{Access, Directory, Open as Options};

const READ: Options = Options {
    access: Access::Read,
    create: false,
    exclusive: false,
    truncate: false,
    mode: 0,
};
const VIRTUAL_INDEX_CAP: u64 = 8 << 20;
const VERIFY_LIMIT: u64 = armr_package::VIRTUAL_ASSET_MEMBER_CAP;

fn numeric_backing_name(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Files {
    fn virtual_package(&self) -> Result<(usize, Directory)> {
        if self.mounts.iter().any(|m| {
            let mut parts = m.prefix.trim_start_matches('/').split('/');
            parts.next().is_some_and(|root| {
                armr_platform::contained::names_equivalent(root.as_bytes(), b"app").unwrap_or(true)
            }) && m.prefix != "/app"
        }) {
            return Err(13);
        }
        let mount = self.asset_package()?;
        let index = self
            .mounts
            .iter()
            .position(|m| std::ptr::eq(m, mount))
            .ok_or(13)?;
        let root =
            Directory::new(mount.dir.try_clone().map_err(errno)?.into_std_file()).map_err(errno)?;
        Ok((index, root))
    }

    fn virtual_index(&self) -> Result<Option<&VirtualAssetIndex>> {
        let cached = self.virtual_asset_index.get_or_init(|| {
            let Some(mount) = self.mounts.iter().find(|m| m.prefix == "/app") else {
                return Ok(None);
            };
            let root = Directory::new(mount.dir.try_clone().map_err(errno)?.into_std_file())
                .map_err(errno)?;
            let mut file = match root.open(&[VIRTUAL_ASSET_INDEX_NAME.as_bytes()], READ) {
                Ok(file) => file,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(errno(e)),
            };
            self.virtual_package()?;
            let metadata = file.metadata().map_err(errno)?;
            if !metadata.is_file() || metadata.len() > VIRTUAL_INDEX_CAP {
                return Err(13);
            }
            let len = metadata.len();
            let mut bytes = Vec::with_capacity(len as usize);
            (&mut file)
                .take(len.saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(errno)?;
            if bytes.len() as u64 != len {
                return Err(13);
            }
            VirtualAssetIndex::parse(&bytes).ok_or(13).map(Some)
        });
        match cached {
            Ok(Some(index)) => Ok(Some(index)),
            Ok(None) => Ok(None),
            Err(e) => Err(*e),
        }
    }

    pub(super) fn virtual_entry(&self, full_name: &str) -> Result<Option<VirtualAssetEntry>> {
        let Some(index) = self.virtual_index()? else {
            return Ok(None);
        };
        let entry = index.get(full_name).ok_or(2)?;
        Ok(Some(entry))
    }

    fn open_virtual_backing(root: &Directory, entry: VirtualAssetEntry) -> Result<File> {
        if entry.length > VERIFY_LIMIT {
            return Err(75);
        }
        let backing = entry.backing_name();
        if !numeric_backing_name(&backing) {
            return Err(13);
        }
        let mut file = root
            .open(
                &[VIRTUAL_ASSET_DATA_NAME.as_bytes(), backing.as_bytes()],
                READ,
            )
            .map_err(errno)?;
        let metadata = file.metadata().map_err(errno)?;
        if !metadata.is_file() || metadata.len() != entry.length {
            return Err(13);
        }
        let mut hasher = crc32fast::Hasher::new();
        let mut buffer = [0u8; 64 * 1024];
        let mut limited = (&mut file).take(entry.length.saturating_add(1));
        let mut total = 0u64;
        loop {
            let read = limited.read(&mut buffer).map_err(errno)?;
            if read == 0 {
                break;
            }
            total += read as u64;
            hasher.update(&buffer[..read]);
        }
        if total != entry.length || hasher.finalize() != entry.crc {
            return Err(13);
        }
        file.seek(SeekFrom::Start(0)).map_err(errno)?;
        Ok(file)
    }

    pub(super) fn virtual_file(
        &self,
        full_name: &str,
    ) -> Result<Option<(File, VirtualAssetEntry)>> {
        let Some(entry) = self.virtual_entry(full_name)? else {
            return Ok(None);
        };
        let (_, root) = self.virtual_package()?;
        let file = Self::open_virtual_backing(&root, entry)?;
        Ok(Some((file, entry)))
    }

    pub(crate) fn virtual_asset_file(
        &self,
        full_name: &str,
    ) -> Result<Option<(File, VirtualAssetEntry)>> {
        self.virtual_file(full_name)
    }

    pub(crate) fn virtual_asset_fd(&self, name: &str) -> Result<Option<i32>> {
        let Some((file, _)) = self.virtual_file(name)? else {
            return Ok(None);
        };
        let mount = self.asset_package()?;
        let mount_index = self
            .mounts
            .iter()
            .position(|m| std::ptr::eq(m, mount))
            .ok_or(13)?;
        let mut open = Open::new(Source::Disk(file), true, false);
        open.mount = Some(mount_index);
        let mut table = lock(&self.table);
        let fd = table.add(open)? as i32;
        table.cloexec.insert(fd);
        Ok(Some(fd))
    }

    pub(crate) fn virtual_asset_catalog(
        &self,
        name: &str,
        include_dirs: bool,
    ) -> Result<Option<Vec<String>>> {
        let Some(index) = self.virtual_index()? else {
            return Ok(None);
        };
        let entries = index.catalog(name, include_dirs).ok_or(2)?;
        Ok(Some(entries))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp(name: &str) -> Temp {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "armr-virtual-{}-{}-{}",
            std::process::id(),
            name,
            n
        ));
        std::fs::create_dir_all(&path).unwrap();
        Temp(path)
    }

    fn files(root: &Path) -> Files {
        let mut files = Files::new(1 << 20, 4096);
        files.mount("/app", root, false);
        files
    }

    fn crc(bytes: &[u8]) -> u32 {
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(bytes);
        hasher.finalize()
    }

    fn package(
        root: &Path,
        entries: &[(&str, bool, &[u8], &[u8])],
    ) -> Vec<(String, VirtualAssetEntry)> {
        let mut map = BTreeMap::new();
        for (name, stored, indexed, _) in entries {
            map.insert(
                (*name).to_owned(),
                (*stored, indexed.len() as u64, crc(indexed)),
            );
        }
        let index = VirtualAssetIndex::new(map).expect("valid virtual index");
        let bytes = index.encode();
        let parsed = VirtualAssetIndex::parse(&bytes).expect("parse virtual index");
        std::fs::write(root.join(VIRTUAL_ASSET_INDEX_NAME), &bytes).unwrap();
        let data = root.join(VIRTUAL_ASSET_DATA_NAME);
        std::fs::create_dir_all(&data).unwrap();
        let mut out = Vec::new();
        for (name, _, _, disk) in entries {
            let entry = parsed.get(name).expect("indexed entry");
            std::fs::write(data.join(entry.backing_name()), *disk).unwrap();
            out.push(((*name).to_owned(), entry));
        }
        out
    }

    #[test]
    fn absent_index_is_none() {
        let root = temp("absent");
        let f = files(&root.0);
        assert!(f.virtual_asset_file("assets/missing").unwrap().is_none());
        assert!(f.virtual_asset_catalog("", false).unwrap().is_none());
        assert!(f.virtual_asset_fd("assets/missing").unwrap().is_none());
    }

    #[test]
    fn exact_names_and_aliases_stay_distinct() {
        let root = temp("alias");
        let upper: &[u8] = b"Upper";
        let lower: &[u8] = b"lower";
        let entries = package(
            &root.0,
            &[
                ("assets/Name.bin", true, upper, upper),
                ("assets/name.bin", true, lower, lower),
            ],
        );
        assert_eq!(entries.len(), 2);
        let f = files(&root.0);
        let (mut a, ea) = match f.virtual_asset_file("assets/Name.bin") {
            Ok(Some(value)) => value,
            _ => panic!("expected exact upper entry"),
        };
        let mut bytes = Vec::new();
        a.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.as_slice(), upper);
        assert!(ea.stored);
        let (mut b, _) = match f.virtual_asset_file("assets/name.bin") {
            Ok(Some(value)) => value,
            _ => panic!("expected exact lower entry"),
        };
        let mut bytes = Vec::new();
        b.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.as_slice(), lower);
        assert!(matches!(f.virtual_asset_file("assets/NAME.bin"), Err(2)));
        let fd = f.virtual_asset_fd("assets/Name.bin").unwrap().unwrap();
        let epoch = f.asset_origin("Name.bin", fd).unwrap();
        assert!(f.stored_asset_fd("name.bin", fd, epoch).is_err());
        assert!(f
            .stored_asset_fd("Name.bin", fd, epoch.wrapping_add(1))
            .is_err());
        let (copy, length) = f.stored_asset_fd("Name.bin", fd, epoch).unwrap();
        assert_eq!(length, upper.len() as u64);
        assert_ne!(fd, copy);
        let record = f.record(copy).unwrap();
        let guard = lock(&record);
        let mut actual = Vec::new();
        guard.disk().unwrap().read_to_end(&mut actual).unwrap();
        assert_eq!(actual, upper);
        drop(guard);
        let mut java = f.java_asset("name.bin").unwrap();
        assert_eq!(java.available().unwrap(), lower.len() as u64);
        let mut actual = Vec::new();
        java.read_to_end(&mut actual).unwrap();
        assert_eq!(actual, lower);
        assert!(f.java_asset("NAME.bin").is_err());
        assert_eq!(
            f.asset_catalog("", false).unwrap(),
            vec!["Name.bin", "name.bin"]
        );
    }

    #[test]
    fn crc_and_malformed_index_fail_closed() {
        let root = temp("crc");
        let indexed: &[u8] = b"good";
        let tampered: &[u8] = b"evil";
        package(&root.0, &[("assets/x.bin", true, indexed, tampered)]);
        let f = files(&root.0);
        assert!(matches!(f.virtual_asset_file("assets/x.bin"), Err(13)));

        let bad = temp("malformed");
        std::fs::write(bad.0.join(VIRTUAL_ASSET_INDEX_NAME), b"not-an-index").unwrap();
        let f = files(&bad.0);
        assert!(f.virtual_asset_file("assets/x.bin").is_err());
    }

    #[test]
    fn compressed_java_asset_is_refused() {
        let root = temp("compressed");
        let blob: &[u8] = b"zip";
        package(&root.0, &[("assets/c.bin", false, blob, blob)]);
        let f = files(&root.0);
        assert!(f.virtual_asset_file("assets/c.bin").unwrap().is_some());
        assert!(f.java_descriptor("c.bin").is_err());
    }
}
