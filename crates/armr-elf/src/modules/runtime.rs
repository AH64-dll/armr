//! Transactional guest module registry. Module and host library names are
//! matched only against the owning session's explicit in-memory catalog.
use super::{
    filename,
    static_tls::{StaticTls, TlsTarget},
    ModuleError, ModuleSet, PreparedModules, MAX_MODULES, STRIDE,
};
use crate::VersionRequirement;
use armr_memory::{batch::Batch, AddressSpace, Fault};
use std::collections::{BTreeMap, BTreeSet};
#[path = "introspection.rs"]
pub mod inspect;
const SYMBOLS_MAX: usize = 1 << 16;
const NAME_BYTES_MAX: usize = 8 << 20;
#[derive(Debug)]
pub enum OpenError {
    Busy,
    Stale,
    Limit,
    Quarantined,
    InitOrder,
    NotInitialized,
    Elf(ModuleError),
    Map(Fault),
}
impl From<ModuleError> for OpenError {
    fn from(e: ModuleError) -> Self {
        Self::Elf(e)
    }
}
impl From<Fault> for OpenError {
    fn from(e: Fault) -> Self {
        Self::Map(e)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Open {
    Existing,
    Staged(u64),
}
pub(super) enum GuestSymbol {
    Address(u64),
    Tls(TlsTarget),
}
struct Record {
    name: String,
    exports: BTreeMap<Vec<u8>, u64>,
    versions: BTreeMap<Vec<u8>, BTreeMap<Vec<u8>, u64>>,
    tls: BTreeMap<Vec<u8>, u64>,
    tls_versions: BTreeMap<Vec<u8>, BTreeMap<Vec<u8>, u64>>,
    finalizers: Vec<u64>,
    info: inspect::ModuleInfo,
}
struct Pending {
    token: u64,
    batch: Batch,
    records: Vec<Record>,
    next: u64,
    init: Vec<u64>,
    cursor: usize,
    tls: Option<StaticTls>,
}
pub struct Registry {
    records: Vec<Record>,
    failed: BTreeSet<String>,
    root: Option<String>,
    batches: Vec<Batch>,
    next: u64,
    serial: u64,
    pending: Option<Pending>,
    tls: Option<StaticTls>,
}
impl Registry {
    pub fn new(first_base: u64) -> Result<Self, OpenError> {
        if first_base == 0 || first_base % 4096 != 0 {
            return Err(OpenError::Map(Fault::Invalid));
        }
        Ok(Self {
            records: Vec::new(),
            failed: BTreeSet::new(),
            root: None,
            batches: Vec::new(),
            next: first_base,
            serial: 0,
            pending: None,
            tls: None,
        })
    }
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
    /// Verify live committed mappings before handing out addresses. The trusted
    /// runtime owns their contents and permissions; stale remaps are rejected.
    pub fn validate(&self, mem: &AddressSpace) -> Result<(), OpenError> {
        for m in &self.batches {
            mem.validate_batch(m)?;
        }
        Ok(())
    }
    /// Returns committed guest addresses only. The caller should perform an
    /// executable check before a call; an exported symbol can also be data.
    pub fn export(&self, module: &str, symbol: &[u8]) -> Option<u64> {
        self.records
            .iter()
            .find(|m| m.name == module)?
            .exports
            .get(symbol)
            .copied()
    }
    /// Same lookup order as the C++ host: original main module first, then
    /// dependency load order, skipping the root already tried. Never includes pending objects.
    pub fn global_export(&self, symbol: &[u8]) -> Option<u64> {
        let root = self.root.as_deref()?;
        self.export(root, symbol).or_else(|| {
            self.records
                .iter()
                .filter(|m| m.name != root)
                .find_map(|m| m.exports.get(symbol).copied())
        })
    }
    pub fn committed_names(&self) -> impl Iterator<Item = &str> {
        self.records.iter().map(|m| m.name.as_str())
    }
    pub fn finalizers(&self) -> impl Iterator<Item = u64> + '_ {
        self.records
            .iter()
            .rev()
            .flat_map(|m| m.finalizers.iter().copied())
    }
    /// Pending modules have addressable bytes for their constructors, but are
    /// absent from the public symbol namespace until all constructors return.
    pub fn stage<'a>(
        &mut self,
        root: &str,
        catalog: &BTreeMap<&'a str, &'a [u8]>,
        host_deps: &BTreeSet<&str>,
        host: impl FnMut(&[u8]) -> Option<u64>,
        mem: &mut AddressSpace,
    ) -> Result<Open, OpenError> {
        if self.pending.is_some() {
            return Err(OpenError::Busy);
        }
        filename(root.as_bytes())?;
        if self.failed.contains(root) {
            return Err(OpenError::Quarantined);
        }
        for b in &self.batches {
            mem.validate_batch(b)?;
        }
        if self.records.iter().any(|m| m.name == root) {
            return Ok(Open::Existing);
        }
        let mut already = host_deps.clone();
        already.extend(self.records.iter().map(|m| m.name.as_str()));
        // A guest initializer fault cannot be undone in arbitrary external
        // state. Do not silently reload the same failed module or its dependency.
        let filtered = catalog
            .iter()
            .filter_map(|(&name, &bytes)| (!self.failed.contains(name)).then_some((name, bytes)))
            .collect();
        let plans = PreparedModules::prepare(root, &filtered, self.next, &already)?;
        let prior = |sym: &[u8], version: Option<VersionRequirement<'_>>| match version {
            Some(r) => self
                .records
                .iter()
                .find(|m| m.name.as_bytes() == r.library)?
                .versions
                .get(sym)?
                .get(r.version)
                .copied(),
            None => self
                .records
                .iter()
                .find_map(|m| m.exports.get(sym).copied()),
        };
        let set = if let Some(tls) = &self.tls {
            plans.link_with_prior_tls(
                prior,
                |sym, version| match version {
                    Some(r) => {
                        let m = self
                            .records
                            .iter()
                            .find(|m| m.name.as_bytes() == r.library)?;
                        tls.target(&m.name, *m.tls_versions.get(sym)?.get(r.version)?)
                    }
                    None => self
                        .records
                        .iter()
                        .find_map(|m| tls.target(&m.name, *m.tls.get(sym)?)),
                },
                host,
            )?
        } else {
            plans.link_with_prior(prior, host)?
        };
        self.publish(set, None, mem)
    }
    /// Prepare one complete startup graph including an immutable initial-exec
    /// TLS template. No later transaction may add TLS template storage.
    pub fn stage_static_tls(
        &mut self,
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        host_deps: &BTreeSet<&str>,
        host: impl FnMut(&[u8]) -> Option<u64>,
        mem: &mut AddressSpace,
    ) -> Result<(u64, StaticTls), OpenError> {
        if self.pending.is_some()
            || !self.records.is_empty()
            || !self.failed.is_empty()
            || self.tls.is_some()
        {
            return Err(OpenError::Busy);
        }
        let plans = PreparedModules::prepare(root, catalog, self.next, host_deps)?;
        let (set, tls) = plans.link_static_tls(host)?;
        let Open::Staged(token) = self.publish(set, Some(tls.clone()), mem)? else {
            return Err(OpenError::Busy);
        };
        Ok((token, tls))
    }
    pub fn static_tls(&self) -> Option<&StaticTls> {
        self.tls.as_ref()
    }
    pub(super) fn tls_for(&self, token: Option<u64>) -> Option<&StaticTls> {
        self.tls
            .as_ref()
            .or_else(|| token.and_then(|t| self.pending(t).ok()?.tls.as_ref()))
    }
    fn publish(
        &mut self,
        set: ModuleSet<'_>,
        tls: Option<StaticTls>,
        mem: &mut AddressSpace,
    ) -> Result<Open, OpenError> {
        if set.modules().len() + self.records.len() + self.failed.len() > MAX_MODULES {
            return Err(OpenError::Limit);
        }
        let next = self
            .next
            .checked_add(STRIDE * (set.modules().len() as u64))
            .ok_or(OpenError::Limit)?;
        let token = self.serial.checked_add(1).ok_or(OpenError::Limit)?;
        // Cap retained names across the session, not separately per object.
        let mut syms = 0usize;
        let mut name_bytes = 0usize;
        for m in &self.records {
            syms += m.exports.len();
            name_bytes += m.exports.keys().map(Vec::len).sum::<usize>();
            syms += m.tls.len();
            name_bytes += m.tls.keys().map(Vec::len).sum::<usize>();
            for (name, vs) in m.versions.iter().chain(&m.tls_versions) {
                syms += vs.len();
                name_bytes += name.len() + vs.keys().map(Vec::len).sum::<usize>();
            }
        }
        let mut records = Vec::new();
        let mut image = set.address_space(mem.remaining_bytes(), mem.remaining_regions())?;
        let mut retained = self.records.iter().map(|r| r.info.size).sum();
        for m in set.modules() {
            let mut exports = BTreeMap::new();
            for (name, address) in m.metadata.exports() {
                syms += 1;
                name_bytes += name.len();
                if syms > SYMBOLS_MAX || name_bytes > NAME_BYTES_MAX {
                    return Err(OpenError::Limit);
                }
                exports.insert(name.to_vec(), address);
            }
            let mut versions: BTreeMap<Vec<u8>, BTreeMap<Vec<u8>, u64>> = BTreeMap::new();
            for (name, version, address) in m.metadata.versioned_exports() {
                syms += 1;
                name_bytes += name.len() + version.len();
                if syms > SYMBOLS_MAX || name_bytes > NAME_BYTES_MAX {
                    return Err(OpenError::Limit);
                }
                versions
                    .entry(name.to_vec())
                    .or_default()
                    .insert(version.to_vec(), address);
            }
            let mut thread_symbols = BTreeMap::new();
            let mut tls_versions: BTreeMap<Vec<u8>, BTreeMap<Vec<u8>, u64>> = BTreeMap::new();
            for (n, off) in m.metadata.tls_exports() {
                syms += 1;
                name_bytes += n.len();
                if syms > SYMBOLS_MAX || name_bytes > NAME_BYTES_MAX {
                    return Err(OpenError::Limit);
                }
                thread_symbols.insert(n.to_vec(), off);
            }
            for (n, v, off) in m.metadata.tls_versioned_exports() {
                syms += 1;
                name_bytes += n.len() + v.len();
                if syms > SYMBOLS_MAX || name_bytes > NAME_BYTES_MAX {
                    return Err(OpenError::Limit);
                }
                tls_versions
                    .entry(n.to_vec())
                    .or_default()
                    .insert(v.to_vec(), off);
            }
            records.push(Record {
                versions,
                tls: thread_symbols,
                tls_versions,
                name: m.name.to_owned(),
                info: inspect::ModuleInfo::stage(
                    m.name,
                    m.metadata.load_plan(),
                    &mut image,
                    &mut retained,
                )?,
                exports,
                finalizers: m.image.finalizers().to_vec(),
            });
        }
        let init = set.initializers().collect::<Vec<_>>();
        let batch = mem.install_batch(image)?;
        self.serial = token;
        self.pending = Some(Pending {
            token,
            batch,
            records,
            next,
            init,
            cursor: 0,
            tls,
        });
        Ok(Open::Staged(token))
    }
    fn pending(&self, token: u64) -> Result<&Pending, OpenError> {
        self.pending
            .as_ref()
            .filter(|p| p.token == token)
            .ok_or(OpenError::Stale)
    }
    pub(super) fn pending_name(&self, token: u64, name: &str) -> bool {
        self.pending(token)
            .is_ok_and(|p| p.records.iter().any(|m| m.name == name))
    }
    pub(super) fn resolve_symbol(
        &self,
        token: Option<u64>,
        scope: Option<&str>,
        symbol: &[u8],
    ) -> Option<GuestSymbol> {
        let pending = token.and_then(|t| self.pending(t).ok());
        let all = || {
            self.records
                .iter()
                .chain(pending.into_iter().flat_map(|p| p.records.iter()))
        };
        let value = |m: &Record| {
            m.exports
                .get(symbol)
                .copied()
                .map(GuestSymbol::Address)
                .or_else(|| {
                    self.tls_for(token)?
                        .target(&m.name, *m.tls.get(symbol)?)
                        .map(GuestSymbol::Tls)
                })
        };
        if let Some(name) = scope {
            return all().find(|m| m.name == name).and_then(value);
        }
        let root = self
            .root
            .as_deref()
            .or_else(|| token.and_then(|t| self.startup_root(t)));
        if let Some(root) = root {
            if let Some(a) = all().find(|m| m.name == root).and_then(value) {
                return Some(a);
            }
        }
        all().find_map(value)
    }
    pub(super) fn startup_root(&self, token: u64) -> Option<&str> {
        if self.root.is_some() {
            return None;
        }
        self.pending(token)
            .ok()?
            .records
            .last()
            .map(|m| m.name.as_str())
    }
    pub(super) fn validate_pending(&self, token: u64, mem: &AddressSpace) -> Result<(), OpenError> {
        mem.validate_batch(&self.pending(token)?.batch)
            .map_err(Into::into)
    }
    pub fn next_initializer(&self, token: u64) -> Result<Option<u64>, OpenError> {
        let p = self.pending(token)?;
        Ok(p.init.get(p.cursor).copied())
    }
    /// Only the trusted execution owner calls this after a genuine guest return.
    pub fn initializer_returned(&mut self, token: u64, pc: u64) -> Result<(), OpenError> {
        if self.next_initializer(token)? != Some(pc) {
            return Err(OpenError::InitOrder);
        }
        self.pending.as_mut().expect("checked").cursor += 1;
        Ok(())
    }
    pub fn commit(&mut self, token: u64, mem: &AddressSpace) -> Result<(), OpenError> {
        if self.next_initializer(token)?.is_some() {
            return Err(OpenError::NotInitialized);
        }
        mem.validate_batch(&self.pending(token)?.batch)?;
        let p = self.pending.take().expect("checked");
        self.next = p.next;
        if self.root.is_none() {
            self.root = p.records.last().map(|m| m.name.clone());
        }
        if p.tls.is_some() {
            self.tls = p.tls
        }
        self.records.extend(p.records);
        self.batches.push(p.batch);
        Ok(())
    }
    /// Roll back these mappings, not arbitrary side effects of guest code. If a
    /// constructor faulted after making external edits, discard the whole process.
    pub fn rollback(&mut self, token: u64, mem: &mut AddressSpace) -> Result<(), OpenError> {
        self.finish_abort(token, &[], false, mem)
    }
    pub(super) fn finish_abort(
        &mut self,
        token: u64,
        extras: &[&Batch],
        failed: bool,
        mem: &mut AddressSpace,
    ) -> Result<(), OpenError> {
        let p = self.pending(token)?;
        let mut all = Vec::with_capacity(extras.len() + 1);
        all.push(&p.batch);
        all.extend_from_slice(extras);
        mem.remove_batches(&all)?;
        let p = self.pending.take().expect("preflighted");
        if failed {
            self.next = p.next;
            self.failed.extend(p.records.into_iter().map(|m| m.name));
        }
        Ok(())
    }
}
