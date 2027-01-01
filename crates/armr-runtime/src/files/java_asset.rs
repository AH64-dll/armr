//! Read-only Java AssetManager capability. It never consults the host CWD or
//! exposes a guest descriptor that can be closed or accidentally reused.
use super::*;
pub(crate) struct JavaAsset {
    file: File,
    audit: Option<(String, u64, u64)>,
    opened: Arc<AtomicU64>,
    served: Arc<AtomicU64>,
}
#[derive(Clone)]
pub(crate) struct JavaDescriptor {
    pub(super) record: Option<Record>,
    pub(crate) length: u64,
}
impl JavaDescriptor {
    pub(crate) fn valid(&self) -> bool {
        self.record.is_some()
    }
    pub(crate) fn close(&mut self) {
        self.record = None;
    }
}
impl Files {
    pub(super) fn asset_package(&self) -> Result<&Mount> {
        let mut package = self.mounts.iter().filter(|m| m.prefix == "/app");
        let mount = package.next().filter(|m| !m.writable).ok_or(13)?;
        if package.next().is_some()
            || self.mounts.iter().any(|m| {
                m.prefix.strip_prefix("/app/").is_some_and(|p| {
                    let reserved = |name: &str| {
                        p.split('/').next().is_some_and(|part| {
                            armr_platform::contained::names_equivalent(
                                part.as_bytes(),
                                name.as_bytes(),
                            )
                            .unwrap_or(true)
                        })
                    };
                    reserved("assets")
                        || reserved("res")
                        || reserved(armr_package::ASSET_INDEX_NAME)
                        || reserved(armr_package::VIRTUAL_ASSET_INDEX_NAME)
                        || reserved(armr_package::VIRTUAL_ASSET_DATA_NAME)
                })
            })
        {
            return Err(13);
        }
        Ok(mount)
    }

    pub(crate) fn asset_origin(&self, name: &str, fd: i32) -> Option<u64> {
        if name.len() > 4096 || !name.split('/').all(super::portable_java_component) {
            return None;
        }
        let mount = self.asset_package().ok()?;
        let mount_index = self.mounts.iter().position(|m| std::ptr::eq(m, mount))?;
        let (record, epoch) = {
            let table = lock(&self.table);
            (table.fds.get(&fd)?.clone(), *table.fd_epochs.get(&fd)?)
        };
        let file = lock(&record);
        if !file.read || file.write || file.mount != Some(mount_index) || file.disk().is_err() {
            return None;
        }
        Some(epoch)
    }

    // Validate stored (not ZIP-compressed) member bytes against the import
    // index before issuing either Android asset descriptor representation.
    fn verified_stored_asset(&self, name: &str) -> Result<(Open, u64)> {
        use armr_platform::contained::{Access, Directory, Open as Options};
        const READ: Options = Options {
            access: Access::Read,
            create: false,
            exclusive: false,
            truncate: false,
            mode: 0,
        };
        const VERIFY_LIMIT: u64 = 512 << 20;
        let mount = self.asset_package()?;
        if name.len() > 4096 || !name.split('/').all(super::portable_java_component) {
            return Err(13);
        }
        let full_name = format!("assets/{name}");
        if let Some(entry) = self.virtual_entry(&full_name)? {
            // Compressed package members support an independent read cursor,
            // not Android's direct descriptor capability.
            if !entry.stored {
                return Err(13);
            }
            if entry.length > VERIFY_LIMIT {
                return Err(75);
            }
            let (file, verified) = self.virtual_asset_file(&full_name)?.ok_or(2)?;
            if entry != verified {
                return Err(13);
            }
            let mut owned = Open::new(Source::Disk(file), true, false);
            owned.mount = self.mounts.iter().position(|m| std::ptr::eq(m, mount));
            return Ok((owned, entry.length));
        }
        let root =
            Directory::new(mount.dir.try_clone().map_err(errno)?.into_std_file()).map_err(errno)?;
        let index = self
            .asset_index
            .get_or_init(|| {
                let mut file = root
                    .open(&[armr_package::ASSET_INDEX_NAME.as_bytes()], READ)
                    .ok()?;
                let len = file.metadata().ok()?.len();
                if len > armr_package::ASSET_INDEX_CAP as u64 {
                    return None;
                }
                let mut bytes = Vec::new();
                (&mut file)
                    .take(armr_package::ASSET_INDEX_CAP as u64 + 1)
                    .read_to_end(&mut bytes)
                    .ok()?;
                if bytes.len() as u64 != len {
                    return None;
                }
                armr_package::AssetIndex::parse(&bytes)
            })
            .as_ref()
            .ok_or(2)?;
        let entry = index.get(name).ok_or(2)?;
        if entry.length > VERIFY_LIMIT {
            return Err(75);
        }
        let parts = std::iter::once(b"assets".as_slice())
            .chain(name.split('/').map(str::as_bytes))
            .collect::<Vec<_>>();
        let mut file = root.open(&parts, READ).map_err(errno)?;
        let metadata = file.metadata().map_err(errno)?;
        if !metadata.is_file() || metadata.len() != entry.length {
            return Err(13);
        }
        // Recheck the exact bytes, not simply the equal-size extracted file.
        // Bounded independent read leaves the original AAsset cursor unchanged.
        let mut hash = crc32fast::Hasher::new();
        let mut bytes = [0u8; 64 * 1024];
        let mut limited = (&mut file).take(entry.length + 1);
        let mut count = 0u64;
        loop {
            let n = limited.read(&mut bytes).map_err(errno)?;
            if n == 0 {
                break;
            }
            count += n as u64;
            hash.update(&bytes[..n]);
        }
        if count != entry.length || hash.finalize() != entry.crc {
            return Err(13);
        }
        file.seek(SeekFrom::Start(0)).map_err(errno)?;
        let mut owned = Open::new(Source::Disk(file), true, false);
        owned.mount = self.mounts.iter().position(|m| std::ptr::eq(m, mount));
        Ok((owned, entry.length))
    }
    pub(crate) fn java_descriptor(&self, name: &str) -> Result<JavaDescriptor> {
        let (open, length) = self.verified_stored_asset(name)?;
        Ok(JavaDescriptor {
            record: Some(Arc::new(Mutex::new(open))),
            length,
        })
    }

    /// Reopen the exact originally stored member, with an independent cursor.
    /// The returned guest fd belongs to the caller, not the AAsset.
    pub(crate) fn stored_asset_fd(&self, name: &str, fd: i32, epoch: u64) -> Result<(i32, u64)> {
        if self.asset_origin(name, fd) != Some(epoch) {
            return Err(9);
        }
        let (owned, length) = self.verified_stored_asset(name)?;
        let file = owned.disk()?;
        let record = {
            let table = lock(&self.table);
            if table.fd_epochs.get(&fd) != Some(&epoch) {
                return Err(9);
            }
            table.fds.get(&fd).cloned().ok_or(9)?
        };
        {
            let original = lock(&record);
            if !original.read || original.write {
                return Err(13);
            }
            let old = same_file::Handle::from_file(original.disk()?.try_clone().map_err(errno)?)
                .map_err(errno)?;
            let new =
                same_file::Handle::from_file(file.try_clone().map_err(errno)?).map_err(errno)?;
            if old != new {
                return Err(13);
            }
        }
        let mut table = lock(&self.table);
        if table.fd_epochs.get(&fd) != Some(&epoch) {
            return Err(9);
        }
        let descriptor = table.add(owned)? as i32;
        table.cloexec.insert(descriptor);
        Ok((descriptor, length))
    }

    /// Enumerate the mounted, extracted base assets only. NDK callers want
    /// ordinary files; Java AssetManager.list additionally names directories.
    pub(crate) fn asset_catalog(&self, name: &str, include_dirs: bool) -> Result<Vec<String>> {
        use super::java_data::{open_private_chain, portable_java_component};
        if !name.is_empty() && !name.split('/').all(portable_java_component) {
            return Err(13);
        }
        let path = if name.is_empty() {
            "/app/assets".to_owned()
        } else {
            format!("/app/assets/{name}")
        };
        if path.len() > self.max_path as usize {
            return Err(36);
        }
        if let Some(names) = self.virtual_asset_catalog(name, include_dirs)? {
            return Ok(names);
        }
        let mount = self.asset_package()?;
        let loc = self.location(&path)?;
        if !std::ptr::eq(loc.mount, mount) {
            return Err(13);
        }
        let dir = match open_private_chain(&loc.mount.dir, loc.path, false) {
            Ok(dir) => dir,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(errno(e)),
        };
        let mut names = Vec::new();
        let mut bytes = 0usize;
        for (i, entry) in dir.entries().map_err(errno)?.enumerate() {
            if i >= 4096 {
                return Err(75);
            }
            let entry = entry.map_err(errno)?;
            let kind = entry.file_type().map_err(errno)?;
            if !(kind.is_file() || include_dirs && kind.is_dir()) {
                continue;
            }
            let Some(name) = entry
                .file_name()
                .into_string()
                .ok()
                .filter(|n| portable_java_component(n))
            else {
                continue;
            };
            bytes = bytes.checked_add(name.len()).ok_or(75)?;
            if bytes > 1 << 20 {
                return Err(75);
            }
            names.push(name);
        }
        names.sort_unstable();
        Ok(names)
    }
    pub(crate) fn java_asset(&self, name: &str) -> Result<JavaAsset> {
        let (base, rel, virtual_name) = if let Some(s) = name.strip_prefix("/app/") {
            ("/app/", s, s.to_owned())
        } else {
            ("/app/assets/", name, format!("assets/{name}"))
        };
        if rel.split('/').any(|c| matches!(c, "" | "." | "..")) || rel.contains(['\0', '\\', ':']) {
            return Err(13);
        }
        if base.len().saturating_add(rel.len()) > self.max_path as usize {
            return Err(36);
        }
        let path = format!("{base}{rel}");
        let virtual_file =
            if virtual_name.starts_with("assets/") || virtual_name.starts_with("res/") {
                self.virtual_asset_file(&virtual_name)?
            } else {
                None
            };
        let file = if let Some((file, _)) = virtual_file {
            file
        } else {
            let loc = self.location(&path)?;
            let mut options = OpenOptions::new();
            options.read(true);
            #[cfg(unix)]
            {
                use cap_std::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NONBLOCK);
            }
            let file = loc
                .mount
                .dir
                .open_with(loc.path, &options)
                .map_err(errno)?
                .into_std();
            if !file.metadata().map_err(errno)?.is_file() {
                return Err(13);
            }
            file
        };
        self.java_opened.fetch_add(1, Ordering::Relaxed);
        let audit = (path.contains("catalog.json") || path.ends_with(".bundle")).then_some((
            path,
            0,
            1469598103934665603,
        ));
        Ok(JavaAsset {
            file,
            audit,
            opened: self.java_opened.clone(),
            served: self.served.clone(),
        })
    }
}
impl JavaAsset {
    pub(crate) fn available(&mut self) -> io::Result<u64> {
        Ok(self
            .file
            .metadata()?
            .len()
            .saturating_sub(self.file.stream_position()?))
    }
    pub(crate) fn skip(&mut self, count: i64) -> io::Result<u64> {
        let n = (count.max(0) as u64).min(self.available()?);
        self.file.seek(SeekFrom::Current(n as i64))?;
        Ok(n)
    }
}
impl Read for JavaAsset {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(out)?;
        if let Some((_, count, hash)) = &mut self.audit {
            for &v in &out[..n] {
                *hash = (*hash ^ u64::from(v)).wrapping_mul(1099511628211);
            }
            *count = count.saturating_add(n as u64);
        }
        Ok(n)
    }
}
impl Drop for JavaAsset {
    fn drop(&mut self) {
        self.opened.fetch_sub(1, Ordering::Relaxed);
        if let Some((path, count, hash)) = &self.audit {
            crate::log(&format!(
                "ISOMR_CONTENT_SUM path={path} served={count} fnv={hash:016x}"
            ));
            self.served.fetch_add(1, Ordering::Relaxed);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_cursor_respects_mount_and_closes_once() {
        let tmp = std::env::temp_dir().join(format!("armr-java-asset-{}", std::process::id()));
        let root = tmp.join("app");
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets").join("catalog.json"), b"hi\xff!").unwrap();
        std::fs::write(tmp.join("outside"), b"out of scope").unwrap();
        let mut files = Files::new(65536, 4096);
        files.mount("/app", &root, false);
        assert!(files.configure("/app"));
        let mut file = files.java_asset("catalog.json").unwrap();
        assert_eq!(files.count(1), 1);
        assert_eq!(file.available().unwrap(), 4);
        assert_eq!(file.skip(-1).unwrap(), 0);
        let mut b = [0; 1];
        file.read_exact(&mut b).unwrap();
        assert_eq!(b, [b'h']);
        assert_eq!(file.skip(1).unwrap(), 1);
        file.read_exact(&mut b).unwrap();
        assert_eq!(b, [255]);
        assert_eq!(file.skip(99).unwrap(), 1);
        assert_eq!(file.read(&mut b).unwrap(), 0);
        for path in [
            "/etc/passwd",
            "../outside",
            "/app/../outside",
            "",
            "./catalog.json",
            "assets/",
            "x:y",
            "x\\y",
            "/app//assets/catalog.json",
            "/app/assets/missing",
        ] {
            assert!(files.java_asset(path).is_err(), "{path}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(tmp.join("outside"), root.join("assets").join("link"))
                .unwrap();
            assert!(files.java_asset("link").is_err());
        }
        drop(file);
        assert_eq!(files.count(1), 0);
        assert_eq!(files.count(3), 1);
        let second = files.java_asset("/app/assets/catalog.json").unwrap();
        drop(second);
        assert_eq!(files.count(3), 2);
        // Release the directory capability before deleting its mount on Windows.
        drop(files);
        std::fs::remove_dir_all(tmp).unwrap();
    }
}
