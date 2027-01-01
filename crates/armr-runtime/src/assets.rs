//! Android NDK assets. Only guest paths reach the mounted file system.
//! Keep the descriptor, guest handle and optional pinned buffer together.
use crate::{Call, Host, Outcome};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

#[derive(Default)]
pub struct Assets(Mutex<State>);

#[derive(Default)]
struct State {
    manager: Option<u64>,
    owned: bool,
    adopted: Option<u64>,
    dirs: BTreeMap<u64, AssetDir>,
    open: BTreeMap<u64, Asset>,
    stopped: bool,
}

struct AssetDir {
    names: Vec<String>,
    next: usize,
    name_buffer: u64,
}

fn dir_token() -> Option<u64> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0x4144_0000_0000_0001);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
        (n < 0x4145_0000_0000_0000).then(|| n + 1)
    })
    .ok()
}

struct Asset {
    fd: i32,
    buffer: Option<(u64, u64)>,
    origin: Option<(String, u64)>,
}

impl Asset {
    fn extent(&self, host: &Host) -> Option<(i64, i64)> {
        let pos = host.file_seek(self.fd, 0, 1);
        if pos < 0 {
            return None;
        }
        let len = host.file_seek(self.fd, 0, 2);
        (host.file_seek(self.fd, pos, 0) == pos && len >= 0).then_some((pos, len))
    }

    fn seek(&self, host: &Host, offset: i64, origin: i32) -> Option<i64> {
        let (pos, len) = self.extent(host)?;
        let base = match origin {
            0 => 0,
            1 => pos,
            2 => len,
            _ => return None,
        };
        let target = base.checked_add(offset)?;
        ((0..=len).contains(&target) && host.file_seek(self.fd, target, 0) == target)
            .then_some(target)
    }

    fn pin(&mut self, host: &Host, limit: u64) -> Option<(u64, u64)> {
        if let Some((address, len)) = self.buffer {
            return (len <= limit).then_some((address, len));
        }
        let (pos, len) = self.extent(host)?;
        let len = len as u64;
        if len > limit {
            return None;
        }
        let address = host.allocate(len.max(1), len == 0)?;
        let mut done = 0;
        if host.file_seek(self.fd, 0, 0) == 0 {
            while done < len {
                let size = (len - done).min(1 << 20);
                let Some(to) = address.checked_add(done) else {
                    break;
                };
                let n = host.file_read(self.fd, to, size);
                if n <= 0 || n as u64 > size {
                    break;
                }
                done += n as u64;
            }
        }
        if host.file_seek(self.fd, pos, 0) != pos || done != len {
            host.release(address);
            return None;
        }
        self.buffer = Some((address, len));
        self.buffer
    }

    fn dispose(self, host: &Host, handle: u64) -> Outcome {
        let closed = host.file_close(self.fd) == 0;
        let freed = self.buffer.is_none_or(|(address, _)| host.release(address));
        if !host.release(handle) || !freed {
            return Err("bionic asset cleanup failed".into());
        }
        if !closed {
            return Err("AAsset_close file descriptor is invalid".into());
        }
        Ok(())
    }
}

impl Assets {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// AImageDecoder borrows only an already-open mounted AAsset. Hold
    /// its owner lock through the copy so a racing close cannot free the
    /// pinned bytes in between. No path or host descriptor is exposed.
    pub(crate) fn copy_encoded_image(
        &self,
        host: &Host,
        handle: u64,
        limit: usize,
    ) -> Result<Vec<u8>, i32> {
        let mut state = self.lock();
        let asset = state.open.get_mut(&handle).ok_or(-5)?;
        let (_, len) = asset.extent(host).ok_or(-7)?;
        let n = usize::try_from(len).map_err(|_| -6)?;
        if n > limit {
            return Err(-9);
        }
        let (ptr, length) = asset.pin(host, limit as u64).ok_or(-7)?;
        if length != len as u64 {
            return Err(-7);
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(n).map_err(|_| -8)?;
        bytes.resize(n, 0);
        if n != 0 && !host.read(ptr, &mut bytes) {
            return Err(-8);
        }
        Ok(bytes)
    }
    // An AConfiguration snapshot is derived only from a live manager minted
    // after the real JNI asset-manager check, never a legacy adopted token.
    pub(crate) fn is_configuration_manager(&self, handle: u64) -> bool {
        let state = self.lock();
        !state.stopped && state.owned && handle != 0 && state.manager == Some(handle)
    }
    pub fn count(&self, managers: bool) -> usize {
        let state = self.lock();
        if managers {
            usize::from(state.manager.or(state.adopted).unwrap_or(0) != 0)
        } else {
            state.open.len() + state.dirs.len()
        }
    }
    pub fn shutdown(&self, host: &Host) -> Outcome {
        let mut state = self.lock();
        state.stopped = true;
        let mut result = Ok(());
        for (handle, asset) in std::mem::take(&mut state.open) {
            result = result.and(asset.dispose(host, handle));
        }
        for (_, dir) in std::mem::take(&mut state.dirs) {
            if !host.release(dir.name_buffer) {
                result = Err("asset directory cleanup failed".into());
            }
        }
        state.adopted = None;
        if let Some(manager) = state.manager.take() {
            if state.owned && !host.release(manager) {
                return Err("asset manager cleanup failed".into());
            }
        }
        result
    }
    pub fn copy(
        &self,
        host: &Host,
        handle: u64,
        limit: usize,
        receive: impl FnOnce(u64, usize) -> bool,
    ) -> Outcome {
        let mut state = self.lock();
        let asset = state
            .open
            .get_mut(&handle)
            .ok_or("local asset copy handle is invalid")?;
        let (address, len) = asset
            .pin(host, limit as u64)
            .ok_or("local asset copy buffer is unavailable or exceeds its bound")?;
        if !receive(address, len as usize) {
            return Err("local asset copy guest buffer is unreadable".into());
        }
        Ok(())
    }
}

pub fn from_java(c: &mut Call) -> Outcome {
    let env = c.x(0);
    c.ret(0)?;
    if !c.host.valid_asset_manager(env, c.x(1)) {
        return Err("AAssetManager_fromJava JNI provenance is invalid".into());
    }
    let mut state = c.runtime.assets.lock();
    if state.stopped {
        return Err("asset manager is shut down".into());
    }
    if state.manager.unwrap_or(0) == 0 {
        state.manager = Some(
            c.host
                .allocate(8, true)
                .ok_or("AAssetManager_fromJava guest handle allocation failed")?,
        );
        state.owned = true;
    }
    c.ret(state.manager.unwrap_or(0))
}

// The second slice is the legacy diagnostic key. Never log the path itself.
fn resolve(name: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let (prefix, key): (&[u8], _) = if let Some(data) = name.strip_prefix(b"/data/") {
        (b"/data/", data)
    } else if name.starts_with(b"/app/") {
        (b"/", &name[1..])
    } else if let Some(single) = name.strip_prefix(b"/") {
        if single.contains(&b'/') {
            return None;
        }
        (b"/data/", single)
    } else {
        (b"/app/assets/", name)
    };
    if key.iter().any(|b| matches!(b, 0 | b'\\' | b':'))
        || key
            .split(|&b| b == b'/')
            .any(|part| matches!(part, b"" | b"." | b".."))
    {
        return None;
    }
    Some(([prefix, key, b"\0"].concat(), key))
}

fn trace(key: &[u8], outcome: &str) -> String {
    fn fingerprint(key: &[u8]) -> u64 {
        key.iter().fold(1469598103934665603u64, |v, &b| {
            (v ^ u64::from(b)).wrapping_mul(1099511628211)
        })
    }
    let category = if key.starts_with(b"assets/res_output/") {
        "assets-res-output"
    } else if key.starts_with(b"res_output/") {
        "res-output"
    } else if key.starts_with(b"assets/") {
        "assets-prefix"
    } else {
        "other"
    };
    let base = key.rsplit(|&b| b == b'/').next().unwrap_or_default();
    format!(
        "trace:asset-open-{category}-len{}-fnv{:x}-basefnv{:x}-{outcome}",
        key.len(),
        fingerprint(key),
        fingerprint(base)
    )
}

pub fn open(c: &mut Call) -> Outcome {
    let manager = c.x(0);
    c.ret(0)?;
    let mut state = c.runtime.assets.lock();
    if state.stopped || c.x(2) as u32 > 3 {
        return Err("AAssetManager_open arguments are invalid".into());
    }
    let valid = if state.manager == Some(manager) || state.adopted == Some(manager) {
        true
    } else if state.manager.is_none() && state.adopted.is_none() && manager != 0 {
        state.adopted = Some(manager);
        true
    } else {
        false
    };
    if !valid {
        return Err("AAssetManager_open arguments are invalid".into());
    }
    if c.x(1) == 0 {
        return Err("AAssetManager_open name pointer is null".into());
    }
    let name = c
        .host
        .string(c.x(1), 32768)
        .ok_or("AAssetManager_open name is unreadable or exceeds its bound")?;
    let Some((path, key)) = resolve(&name) else {
        c.trace = Some(
            if name.is_empty() {
                "trace:asset-open-empty-miss"
            } else {
                "trace:asset-open-miss"
            }
            .into(),
        );
        return Ok(());
    };
    let host = c.host;
    // Only relative Android AssetManager names use the exact virtual index.
    // An installed index is authoritative: no host-case fallback for misses.
    let virtual_fd = if let (false, Ok(name), Some(files)) = (
        name.starts_with(b"/"),
        std::str::from_utf8(&name),
        host.filesystem(),
    ) {
        match files.virtual_asset_fd(&format!("assets/{name}")) {
            Ok(fd) => fd,
            Err(2) => {
                c.trace = Some(trace(key, "miss"));
                return Ok(());
            }
            Err(error) => return Err(format!("AAssetManager_open virtual lookup failed: {error}")),
        }
    } else {
        None
    };
    let fd = if let Some(fd) = virtual_fd {
        fd
    } else {
        let at = host
            .allocate(path.len() as u64, false)
            .ok_or("AAssetManager_open path staging failed")?;
        if !host.write(at, &path) {
            host.release(at);
            return Err("AAssetManager_open path staging failed".into());
        }
        let fd = host.file_open(at, 0, 0);
        if !host.release(at) {
            if fd >= 0 {
                host.file_close(fd);
            }
            return Err("AAssetManager_open path cleanup failed".into());
        }
        if fd < 0 {
            c.trace = Some(trace(key, "miss"));
            return Ok(());
        }
        fd
    };
    let Some(handle) = host.allocate(8, true) else {
        host.file_close(fd);
        return Err("AAssetManager_open guest handle allocation failed".into());
    };
    let origin = if state.owned && state.manager == Some(manager) && !name.starts_with(b"/") {
        std::str::from_utf8(&name).ok().and_then(|name| {
            host.filesystem()?
                .asset_origin(name, fd)
                .map(|epoch| (name.to_owned(), epoch))
        })
    } else {
        None
    };
    state.open.insert(
        handle,
        Asset {
            fd,
            buffer: None,
            origin,
        },
    );
    c.trace = Some(trace(key, "hit"));
    c.ret(handle)
}

pub fn open_dir(c: &mut Call) -> Outcome {
    let manager = c.x(0);
    c.ret(0)?;
    let mut state = c.runtime.assets.lock();
    if state.stopped || !state.owned || state.manager != Some(manager) || state.dirs.len() >= 128 {
        return Ok(());
    }
    let Some(name) = c
        .host
        .string(c.x(1), 4096)
        .and_then(|n| String::from_utf8(n).ok())
    else {
        return Ok(());
    };
    let Some(names) = c
        .host
        .filesystem()
        .and_then(|f| f.asset_catalog(&name, false).ok())
    else {
        return Ok(());
    };
    let Some(id) = dir_token() else {
        return Ok(());
    };
    let Some(name_buffer) = c.host.allocate(256, true) else {
        return Ok(());
    };
    state.dirs.insert(
        id,
        AssetDir {
            names,
            next: 0,
            name_buffer,
        },
    );
    c.ret(id)
}

pub fn dir_next(c: &mut Call) -> Outcome {
    let handle = c.x(0);
    c.ret(0)?;
    let mut state = c.runtime.assets.lock();
    let Some(dir) = state.dirs.get_mut(&handle) else {
        return Ok(());
    };
    let Some(name) = dir.names.get(dir.next) else {
        return Ok(());
    };
    let mut bytes = [0; 256];
    bytes[..name.len()].copy_from_slice(name.as_bytes());
    if !c.host.write(dir.name_buffer, &bytes[..name.len() + 1]) {
        return Err("AAssetDir filename buffer is unavailable".into());
    }
    dir.next += 1;
    c.ret(dir.name_buffer)
}

pub fn rewind_dir(c: &mut Call) -> Outcome {
    let handle = c.x(0);
    c.ret(0)?;
    let mut state = c.runtime.assets.lock();
    let Some(dir) = state.dirs.get_mut(&handle) else {
        return Err("AAssetDir_rewind handle is invalid".into());
    };
    dir.next = 0;
    Ok(())
}

pub fn close_dir(c: &mut Call) -> Outcome {
    let handle = c.x(0);
    c.ret(0)?;
    let mut state = c.runtime.assets.lock();
    let Some(dir) = state.dirs.remove(&handle) else {
        return Err("AAssetDir_close handle is invalid".into());
    };
    if !c.host.release(dir.name_buffer) {
        return Err("AAssetDir_close filename cleanup failed".into());
    }
    Ok(())
}

pub fn close(c: &mut Call) -> Outcome {
    let handle = c.x(0);
    c.ret(0)?;
    let mut state = c.runtime.assets.lock();
    state
        .open
        .remove(&handle)
        .ok_or("AAsset_close handle is invalid")?
        .dispose(c.host, handle)
}

fn query(c: &mut Call, missing: u64, f: impl FnOnce(&mut Asset, &Call) -> Option<u64>) -> Outcome {
    let mut state = c.runtime.assets.lock();
    let value = state.open.get_mut(&c.x(0)).and_then(|a| f(a, c));
    c.ret(value.unwrap_or(missing))
}
pub fn open_fd(c: &mut Call) -> Outcome {
    let handle = c.x(0);
    c.ret(u64::MAX)?;
    let (start, len) = (c.x(1), c.x(2));
    if start == 0
        || len == 0
        || start.checked_add(8).is_none()
        || len.checked_add(8).is_none()
        || (start < len + 8 && len < start + 8)
        || !c.host.writable(start, 8)
        || !c.host.writable(len, 8)
    {
        return Ok(());
    }
    let state = c.runtime.assets.lock();
    let Some(asset) = state.open.get(&handle) else {
        return Ok(());
    };
    let Some((name, epoch)) = &asset.origin else {
        return Ok(());
    };
    let Some((fd, size)) = c
        .host
        .filesystem()
        .and_then(|f| f.stored_asset_fd(name, asset.fd, *epoch).ok())
    else {
        return Ok(());
    };
    if !c.host.write(start, &0u64.to_le_bytes()) || !c.host.write(len, &size.to_le_bytes()) {
        c.host.file_close(fd);
        return Err("AAsset_openFileDescriptor output became unavailable".into());
    }
    c.ret(fd as u64)
}

pub fn is_allocated(c: &mut Call) -> Outcome {
    query(c, 0, |a, _| Some(u64::from(a.buffer.is_some())))
}

pub fn length(c: &mut Call) -> Outcome {
    query(c, u64::MAX, |a, c| Some(a.extent(c.host)?.1 as u64))
}
pub fn remaining(c: &mut Call) -> Outcome {
    query(c, u64::MAX, |a, c| {
        let (pos, len) = a.extent(c.host)?;
        (len - pos).try_into().ok()
    })
}
pub fn seek(c: &mut Call) -> Outcome {
    query(c, u64::MAX, |a, c| {
        Some(a.seek(c.host, c.x(1) as i64, c.x(2) as i32)? as u64)
    })
}
pub fn read(c: &mut Call) -> Outcome {
    query(c, u64::MAX, |a, c| {
        Some(c.host.file_read(a.fd, c.x(1), c.x(2)) as u64)
    })
}
pub fn buffer(c: &mut Call) -> Outcome {
    query(c, 0, |a, c| Some(a.pin(c.host, u64::MAX)?.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mounts_and_components() {
        for (name, expected) in [
            ("sounds/a", "/app/assets/sounds/a"),
            ("/app/assets/a", "/app/assets/a"),
            ("/data/cache/a", "/data/cache/a"),
            ("/save", "/data/save"),
        ] {
            let (path, key) = resolve(name.as_bytes()).unwrap();
            assert_eq!(path, format!("{expected}\0").as_bytes());
            assert!(!trace(key, "hit").contains(name));
        }
        for bad in [
            "",
            ".",
            "..",
            "/etc/passwd",
            "/data/../x",
            "//server",
            "/app//x",
            "a:b",
            "a\\b",
            "a//b",
            "a/./b",
            "x\0y",
            "/data/",
            "x/",
        ] {
            assert!(resolve(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn manager_ownership_and_provenance() {
        use crate::testing::Guest;
        let g = Guest::new();
        assert!(g.try_call("AAssetManager_fromJava", &[1, 3]).is_err());
        let manager = g.call("AAssetManager_fromJava", &[1, 2]);
        assert_ne!(manager, 0);
        assert_eq!(manager, g.call("AAssetManager_fromJava", &[1, 2]));
        assert!(g.try_call("AAssetManager_open", &[0, g.data, 0]).is_err());
        assert!(g
            .try_call("AAssetManager_open", &[manager, g.data, 4])
            .is_err());
        g.runtime.assets.shutdown(&g.runtime.host).unwrap();
        assert_eq!(g.live_allocations(), 0);
        assert!(g.try_call("AAssetManager_fromJava", &[1, 2]).is_err());

        let g = Guest::new();
        let borrowed = g.runtime.host.allocate(8, true).unwrap();
        g.write(g.data, b"../invalid\0");
        assert_eq!(g.call("AAssetManager_open", &[borrowed, g.data, 0]), 0);
        g.runtime.assets.shutdown(&g.runtime.host).unwrap();
        assert_eq!(g.live_allocations(), 1);
        assert!(g.runtime.host.release(borrowed));
    }

    #[cfg(unix)]
    #[test]
    fn cursor_and_pinned_copy() {
        use crate::testing::Guest;

        let g = Guest::new();
        let path = std::env::temp_dir().join(format!("armr-assets-{}", std::process::id()));
        std::fs::write(&path, b"abcdef").unwrap();
        g.write(g.data, format!("{}\0", path.display()).as_bytes());
        let fd = g.call("open", &[g.data, 0, 0]) as i32;
        std::fs::remove_file(path).unwrap();
        let host = &g.runtime.host;
        let handle = host.allocate(8, true).unwrap();
        g.runtime.assets.lock().open.insert(
            handle,
            Asset {
                fd,
                buffer: None,
                origin: None,
            },
        );
        assert_eq!(g.call("AAsset_getLength", &[handle]), 6);
        assert_eq!(g.call("AAsset_getLength64", &[handle]), 6);
        assert_eq!(g.call("AAsset_read", &[handle, g.data, 2]), 2);
        assert_eq!(g.bytes(g.data, 2), b"ab");
        assert_eq!(g.call("AAsset_getRemainingLength", &[handle]), 4);
        for delta in [i64::MIN, i64::MAX, 5, -3] {
            assert_eq!(
                g.call("AAsset_seek64", &[handle, delta as u64, 1]),
                u64::MAX
            );
        }
        assert!(g
            .runtime
            .assets
            .copy(host, handle, 5, |_, _| panic!())
            .is_err());
        let buffer = g.call("AAsset_getBuffer", &[handle]);
        assert_eq!(g.bytes(buffer, 6), b"abcdef");
        assert_eq!(g.call("AAsset_getBuffer", &[handle]), buffer);
        assert!(g
            .runtime
            .assets
            .copy(host, handle, 5, |_, _| panic!())
            .is_err());
        assert_eq!(g.call("AAsset_getRemainingLength64", &[handle]), 4);
        assert_eq!(g.call("AAsset_seek", &[handle, u64::MAX, 2]), 5);
        assert_eq!(g.call("AAsset_getRemainingLength64", &[handle]), 1);
        assert_eq!(g.call("AAsset_seek64", &[handle, 0, 0]), 0);
        assert_eq!(g.call("AAsset_getRemainingLength", &[handle]), 6);
        g.call("AAsset_close", &[handle]);
        assert!(g.try_call("AAsset_close", &[handle]).is_err());
        assert_eq!(g.live_allocations(), 0);
    }
}
