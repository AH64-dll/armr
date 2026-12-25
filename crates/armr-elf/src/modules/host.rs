//! Explicit host service ABI grants. A named ELF version may resolve only when
//! this exact library, version and symbol have been admitted for an actual
//! mapped guest service address. No host dlsym, ambient library or guessed ABI.
use super::filename;
use crate::VersionRequirement;
use std::collections::{BTreeMap, BTreeSet};
pub type HostLibraries = BTreeMap<String, BTreeMap<Vec<u8>, u64>>;
type Grants = BTreeMap<String, BTreeMap<Vec<u8>, BTreeSet<Vec<u8>>>>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Limit,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostBindings {
    libraries: HostLibraries,
    grants: Grants,
    grant_count: usize,
}
const MAX_LIBRARIES: usize = 64;
const MAX_SYMBOLS: usize = 65536;
const MAX_NAME_BYTES: usize = 8 << 20;
impl HostBindings {
    pub fn new(libraries: HostLibraries) -> Result<Self, Error> {
        if libraries.len() > MAX_LIBRARIES {
            return Err(Error::Limit);
        }
        let mut count = 0usize;
        let mut bytes = 0usize;
        for (lib, entries) in &libraries {
            filename(lib.as_bytes()).map_err(|_| Error::Invalid)?;
            count = count.checked_add(entries.len()).ok_or(Error::Limit)?;
            bytes = bytes.checked_add(lib.len()).ok_or(Error::Limit)?;
            for (sym, &address) in entries {
                if sym.is_empty() || sym.len() > 65535 || sym.contains(&0) || address == 0 {
                    return Err(Error::Invalid);
                }
                bytes = bytes.checked_add(sym.len()).ok_or(Error::Limit)?;
            }
            if count > MAX_SYMBOLS || bytes > MAX_NAME_BYTES {
                return Err(Error::Limit);
            }
        }
        Ok(Self {
            libraries,
            grants: BTreeMap::new(),
            grant_count: 0,
        })
    }
    /// A caller can grant only an existing explicit library+symbol. Version
    /// approval is per implemented contract, not an assertion about every
    /// function in that API level. The guest address cannot be replaced here.
    pub fn authorize_version(
        &mut self,
        library: &str,
        symbol: &[u8],
        version: &[u8],
    ) -> Result<(), Error> {
        if version.is_empty() || version.len() > 255 || version.contains(&0) {
            return Err(Error::Invalid);
        }
        if self.library(library).and_then(|m| m.get(symbol)).is_none() {
            return Err(Error::Missing);
        }
        let set = self
            .grants
            .entry(library.to_owned())
            .or_default()
            .entry(symbol.to_vec())
            .or_default();
        if !set.contains(version) {
            if self.grant_count >= MAX_SYMBOLS {
                return Err(Error::Limit);
            }
            set.insert(version.to_vec());
            self.grant_count += 1;
        }
        Ok(())
    }
    pub fn dependencies(&self) -> BTreeSet<&str> {
        self.libraries.keys().map(String::as_str).collect()
    }
    pub fn library(&self, name: &str) -> Option<&BTreeMap<Vec<u8>, u64>> {
        self.libraries.get(name)
    }
    pub fn resolve(&self, symbol: &[u8], req: Option<VersionRequirement<'_>>) -> Option<u64> {
        match req {
            Some(req) => {
                let name = std::str::from_utf8(req.library).ok()?;
                if !self.grants.get(name)?.get(symbol)?.contains(req.version) {
                    return None;
                }
                self.library(name)?.get(symbol).copied()
            }
            None => {
                let mut values = self
                    .libraries
                    .values()
                    .filter_map(|m| m.get(symbol).copied());
                let first = values.next()?;
                if values.all(|v| v == first) {
                    Some(first)
                } else {
                    None
                }
            }
        }
    }
}
