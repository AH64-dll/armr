//! EGL procedure lookup in an immutable, host-issued table of guest ABI thunks.
//! No host function pointer, guessed trap address, service outside EGL/GLES,
//! or unimplemented fallback is ever exposed by this lookup.
use crate::{
    draw::{self, ObjectIo},
    gles, guest_egl,
};
use std::collections::{BTreeMap, BTreeSet};
pub const IMPORTS: &[&str] = &["eglGetProcAddress"];
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    AlreadyBound,
    InvalidEntry,
    Unbound,
    Unmapped,
    Unterminated,
}
#[derive(Default)]
pub struct ProcTable {
    entries: Option<BTreeMap<&'static str, u64>>,
}
impl ProcTable {
    /// The owning ABI driver must supply the actual immutable RX thunks it
    /// generated for this guest, in the same namespace as relocation. A
    /// missing implemented name simply cannot be obtained by lookup.
    pub fn bind(&mut self, entries: &[(&'static str, u64)]) -> Result<(), Error> {
        if self.entries.is_some() {
            return Err(Error::AlreadyBound);
        }
        let mut map = BTreeMap::new();
        let mut used = BTreeSet::new();
        for &(key, address) in entries {
            let graphics = gles::IMPORTS.contains(&key)
                || draw::IMPORTS.contains(&key)
                || crate::info::IMPORTS.contains(&key)
                || crate::strings::IMPORTS.contains(&key)
                || crate::pixels::IMPORTS.contains(&key)
                || IMPORTS.contains(&key)
                || (key.starts_with("egl") && guest_egl::IMPORTS.contains(&key));
            if !graphics {
                continue;
            }
            if address == 0
                || address % 4 != 0
                || !used.insert(address)
                || map.insert(key, address).is_some()
            {
                return Err(Error::InvalidEntry);
            }
        }
        self.entries = Some(map);
        Ok(())
    }
    pub fn lookup(&self, ptr: u64, io: &impl ObjectIo) -> Result<u64, Error> {
        let map = self.entries.as_ref().ok_or(Error::Unbound)?;
        if ptr == 0 {
            return Err(Error::Unmapped);
        }
        let mut bytes = [0u8; 129];
        for n in 0..bytes.len() {
            if !io.read(
                ptr.checked_add(n as u64).ok_or(Error::Unmapped)?,
                &mut bytes[n..n + 1],
            ) {
                return Err(Error::Unmapped);
            }
            if bytes[n] == 0 {
                return Ok(std::str::from_utf8(&bytes[..n])
                    .ok()
                    .and_then(|s| map.get(s))
                    .copied()
                    .unwrap_or(0));
            }
        }
        Err(Error::Unterminated)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Bytes(Vec<u8>);
    impl ObjectIo for Bytes {
        fn read(&self, ptr: u64, buf: &mut [u8]) -> bool {
            let Some(i) = ptr
                .checked_sub(0x1000)
                .and_then(|i| usize::try_from(i).ok())
            else {
                return false;
            };
            let Some(src) = self.0.get(i..i.saturating_add(buf.len())) else {
                return false;
            };
            buf.copy_from_slice(src);
            true
        }
        fn writable(&self, _: u64, _: usize) -> bool {
            false
        }
        fn write(&mut self, _: u64, _: &[u8]) -> bool {
            false
        }
    }
    #[test]
    fn only_registered_graphics_rx_slots_and_well_formed_names() {
        let mut t = ProcTable::default();
        let ask = |t: &ProcTable, b: &[u8]| t.lookup(0x1000, &Bytes(b.to_vec()));
        assert_eq!(ask(&t, b"glClear\0"), Err(Error::Unbound));
        assert_eq!(t.bind(&[("glClear", 7)]), Err(Error::InvalidEntry));
        assert_eq!(
            t.bind(&[("glClear", 12), ("glViewport", 12)]),
            Err(Error::InvalidEntry)
        );
        t.bind(&[
            ("glClear", 12),
            ("malloc", 16),
            ("ANativeWindow_lock", 20),
            ("glPretend", 24),
        ])
        .unwrap();
        assert_eq!(ask(&t, b"glClear\0"), Ok(12));
        for b in [
            b"glViewport\0".as_slice(),
            b"malloc\0",
            b"ANativeWindow_lock\0",
            b"glPretend\0",
            b"\xff\0",
        ] {
            assert_eq!(ask(&t, b), Ok(0))
        }
        assert_eq!(ask(&t, b"glClear"), Err(Error::Unmapped));
        assert_eq!(ask(&t, &[b'z'; 129]), Err(Error::Unterminated));
        assert_eq!(t.bind(&[]), Err(Error::AlreadyBound));
    }
}
