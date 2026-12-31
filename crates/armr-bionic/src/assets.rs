//! Immutable, explicitly supplied app assets and opaque per-session handles.
//! There is no fallback to arbitrary guest-selected host paths or first-handle
//! adoption. Asset buffers are actual read-only guest mappings.
use crate::{DispatchError, Errno, Return};
use armr_memory::{heap::GuestHeap, AddressSpace, Permissions};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
pub(crate) const NAMES: &[&str] = &[
    "AAssetManager_open",
    "AAsset_getLength64",
    "AAsset_getLength",
    "AAsset_getRemainingLength64",
    "AAsset_getRemainingLength",
    "AAsset_read",
    "AAsset_seek64",
    "AAsset_seek",
    "AAsset_getBuffer",
    "AAsset_close",
];
static NEXT: AtomicU64 = AtomicU64::new(1);
const BASE: u64 = 0x7ffe_0000_0000;
fn token() -> Result<u64, Errno> {
    let id = NEXT
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            if n < 0xffff_ffff {
                Some(n + 1)
            } else {
                None
            }
        })
        .map_err(|_| Errno::AGAIN)?;
    Ok(BASE + id * 8)
}
fn valid_name(n: &[u8]) -> bool {
    !n.is_empty()
        && n.len() < 4096
        && !n.starts_with(b"/")
        && !n.iter().any(|b| matches!(b, 0 | b'\\' | b':'))
        && !n
            .split(|&b| b == b'/')
            .any(|c| c.is_empty() || c == b"." || c == b"..")
}
#[derive(Clone, Copy)]
struct Buffer {
    guest: u64,
    id: u64,
}
struct Asset {
    data: Arc<[u8]>,
    position: usize,
    buffer: Option<Buffer>,
}
#[derive(Default)]
pub(crate) struct Assets {
    manager: Option<u64>,
    registered: BTreeMap<Vec<u8>, Arc<[u8]>>,
    open: BTreeMap<u64, Asset>,
    bytes: usize,
}
impl Assets {
    pub(crate) fn manager(&mut self) -> Result<u64, Errno> {
        if let Some(m) = self.manager {
            Ok(m)
        } else {
            let m = token()?;
            self.manager = Some(m);
            Ok(m)
        }
    }
    /// Host-only accessor for the exact immutable registered byte catalog.
    pub(crate) fn read_bound(&self, name: &[u8]) -> Result<Option<Arc<[u8]>>, Errno> {
        if !valid_name(name) {
            return Err(Errno::ACCES);
        }
        Ok(self.registered.get(name).cloned())
    }
    /// The package/session owner registers only bytes it is authorized to read.
    /// Max 128 MiB total and 4096 entries; no archive expansion performed here.
    pub(crate) fn bind(&mut self, name: &[u8], bytes: Vec<u8>) -> Result<(), Errno> {
        if !valid_name(name) {
            return Err(Errno::ACCES);
        }
        if self.registered.contains_key(name) {
            return Err(Errno(17));
        }
        let total = self.bytes.checked_add(bytes.len()).ok_or(Errno::OVERFLOW)?;
        if total > 128 * 1024 * 1024 || self.registered.len() >= 4096 {
            return Err(Errno(12));
        }
        self.registered.insert(name.to_vec(), bytes.into());
        self.bytes = total;
        Ok(())
    }
    fn open(
        &mut self,
        m: &AddressSpace,
        manager: u64,
        name: u64,
        mode: u32,
    ) -> Result<u64, DispatchError> {
        if self.manager != Some(manager) || mode > 3 {
            return Err(DispatchError::InvalidAsset);
        }
        if name == 0 {
            return Err(DispatchError::GuestMemory(Errno::FAULT));
        }
        let mut n = Vec::new();
        for i in 0..4096 {
            let mut b = [0];
            m.read(
                name.checked_add(i)
                    .ok_or(DispatchError::GuestMemory(Errno::FAULT))?,
                &mut b,
            )
            .map_err(DispatchError::HeapFault)?;
            if b[0] == 0 {
                if !valid_name(&n) {
                    return Ok(0);
                }
                let Some(data) = self.registered.get(&n).cloned() else {
                    return Ok(0);
                };
                if self.open.len() >= 4096 {
                    return Ok(0);
                }
                let h = token().map_err(DispatchError::GuestMemory)?;
                self.open.insert(
                    h,
                    Asset {
                        data,
                        position: 0,
                        buffer: None,
                    },
                );
                return Ok(h);
            }
            n.push(b[0]);
        }
        Err(DispatchError::StringScanLimit)
    }
    pub(crate) fn run(
        &mut self,
        m: &mut AddressSpace,
        h: &mut GuestHeap,
        name: &str,
        a: [u64; 6],
    ) -> Result<Return, DispatchError> {
        let ok = |x0| Return {
            x0,
            set_errno: None,
        };
        if name == "AAssetManager_open" {
            return self.open(m, a[0], a[1], a[2] as u32).map(ok);
        }
        let asset = self
            .open
            .get_mut(&a[0])
            .ok_or(DispatchError::InvalidAsset)?;
        match name {
            "AAsset_getLength64" | "AAsset_getLength" => Ok(ok(asset.data.len() as u64)),
            "AAsset_getRemainingLength64" | "AAsset_getRemainingLength" => {
                Ok(ok((asset.data.len() - asset.position) as u64))
            }
            "AAsset_read" => {
                let count = a[2]
                    .min(i32::MAX as u64)
                    .min((asset.data.len() - asset.position) as u64)
                    as usize;
                if count != 0
                    && (a[1] == 0
                        || m.write(a[1], &asset.data[asset.position..asset.position + count])
                            .is_err())
                {
                    return Ok(ok(u64::MAX));
                }
                asset.position += count;
                Ok(ok(count as u64))
            }
            "AAsset_seek64" | "AAsset_seek" => {
                let base = match a[2] as i32 {
                    0 => 0,
                    1 => asset.position,
                    2 => asset.data.len(),
                    _ => return Ok(ok(u64::MAX)),
                };
                let pos = base as i128 + i128::from(a[1] as i64);
                if pos < 0 || pos > asset.data.len() as i128 {
                    return Ok(ok(u64::MAX));
                }
                asset.position = pos as usize;
                Ok(ok(pos as u64))
            }
            "AAsset_getBuffer" => {
                if let Some(b) = asset.buffer {
                    if m.allocation_id(b.guest, asset.data.len().max(1)).ok() != Some(b.id) {
                        return Err(DispatchError::InvalidAsset);
                    }
                    m.check_read(b.guest, asset.data.len().max(1))
                        .map_err(DispatchError::HeapFault)?;
                    return Ok(ok(b.guest));
                }
                let p = match h.pin(m, asset.data.len() as u64) {
                    Ok(v) => v,
                    Err(_) => return Ok(ok(0)),
                };
                if let Err(e) = m
                    .write(p, &asset.data)
                    .and_then(|()| m.protect(p, Permissions::R))
                {
                    let _ = h.unpin(m, p);
                    return Err(DispatchError::HeapFault(e));
                }
                let id = m
                    .allocation_id(p, asset.data.len().max(1))
                    .map_err(DispatchError::HeapFault)?;
                asset.buffer = Some(Buffer { guest: p, id });
                Ok(ok(p))
            }
            "AAsset_close" => {
                if let Some(b) = asset.buffer {
                    h.unpin(m, b.guest).map_err(DispatchError::HeapFault)?;
                }
                self.open.remove(&a[0]);
                Ok(ok(0))
            }
            _ => Err(DispatchError::UnknownImport),
        }
    }
}
