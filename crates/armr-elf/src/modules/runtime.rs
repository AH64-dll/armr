//! Transactional guest module registry. Module and host library names are
//! matched only against the owning session's explicit in-memory catalog.
use super::{
    filename,
    host::HostBindings,
    static_tls::{StaticTls, TlsTarget},
    unversioned, ModuleError, ModuleSet, PreparedModules, MAX_MODULES, STRIDE,
};
use crate::VersionRequirement;
use armr_memory::{batch::Batch, AddressSpace, Fault};
use std::collections::{BTreeMap, BTreeSet};
#[path = "introspection.rs"]
pub mod inspect;
const MAX_PENDING: usize = 8;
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
    batches: Vec<Batch>,
    root_name: String,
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
    pending: Vec<Pending>,
    tls: Option<StaticTls>,
    host_policy: Option<HostBindings>,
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
            pending: Vec::new(),
            tls: None,
            host_policy: None,
        })
    }
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
    /// Verify live committed mappings before handing out addresses. The trusted
    /// runtime owns their contents and permissions; stale remaps and revoked
    /// executable provenance are rejected.
    pub fn validate(&self, mem: &AddressSpace) -> Result<(), OpenError> {
        for m in &self.batches {
            mem.validate_batch(m)?;
        }
        for r in &self.records {
            r.info.validate_code(mem)?;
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
        if self.host_policy.is_some() {
            return Err(OpenError::Stale);
        }
        self.stage_inner(None, root, catalog, host_deps, unversioned(host), mem)
    }
    /// Pin actual explicitly granted host contracts to this loader namespace.
    /// A later operation cannot replace the addresses or add versions behind
    /// existing relocated guest code.
    pub(super) fn check_host(&self, host: &HostBindings) -> Result<(), OpenError> {
        if self.host_policy.as_ref().is_some_and(|h| h != host) {
            return Err(OpenError::Stale);
        }
        Ok(())
    }
    fn pin_host(&mut self, host: &HostBindings) {
        if self.host_policy.is_none() {
            self.host_policy = Some(host.clone())
        }
    }
    pub fn stage_bound(
        &mut self,
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        host: &HostBindings,
        mem: &mut AddressSpace,
    ) -> Result<Open, OpenError> {
        self.check_host(host)?;
        let v = self.stage_inner(
            None,
            root,
            catalog,
            &host.dependencies(),
            |n, v| host.resolve(n, v),
            mem,
        )?;
        self.pin_host(host);
        Ok(v)
    }
    pub(super) fn stage_nested<'a>(
        &mut self,
        parent: u64,
        root: &str,
        catalog: &BTreeMap<&'a str, &'a [u8]>,
        host: &HostBindings,
        mem: &mut AddressSpace,
    ) -> Result<Open, OpenError> {
        self.check_host(host)?;
        let v = self.stage_inner(
            Some(parent),
            root,
            catalog,
            &host.dependencies(),
            |n, v| host.resolve(n, v),
            mem,
        )?;
        self.pin_host(host);
        Ok(v)
    }
    fn stage_inner<'a>(
        &mut self,
        parent: Option<u64>,
        root: &str,
        catalog: &BTreeMap<&'a str, &'a [u8]>,
        host_deps: &BTreeSet<&str>,
        mut host: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
        mem: &mut AddressSpace,
    ) -> Result<Open, OpenError> {
        if self.pending.last().map(|p| p.token) != parent {
            return Err(OpenError::Busy);
        }
        if self.pending.len() >= MAX_PENDING {
            return Err(OpenError::Limit);
        }
        filename(root.as_bytes())?;
        if self.failed.contains(root) {
            return Err(OpenError::Quarantined);
        }
        self.validate(mem)?;
        if let Some(token) = parent {
            self.validate_pending(token, mem)?
        }
        if self.visible_records(parent).any(|m| m.name == root) {
            return Ok(Open::Existing);
        }
        let mut already = host_deps.clone();
        already.extend(self.visible_records(parent).map(|m| m.name.as_str()));
        let filtered = catalog
            .iter()
            .filter_map(|(&name, &bytes)| (!self.failed.contains(name)).then_some((name, bytes)))
            .collect();
        let base = self.pending.last().map(|p| p.next).unwrap_or(self.next);
        let plans = PreparedModules::prepare(root, &filtered, base, &already)?;
        let prior = |sym: &[u8], version: Option<VersionRequirement<'_>>| match version {
            Some(r) => self
                .visible_records(parent)
                .find(|m| m.name.as_bytes() == r.library)?
                .versions
                .get(sym)?
                .get(r.version)
                .copied(),
            None => self
                .visible_records(parent)
                .find_map(|m| m.exports.get(sym).copied()),
        };
        let checked_host = |sym: &[u8], version: Option<VersionRequirement<'_>>| {
            if version.is_some_and(|r| {
                self.visible_records(parent)
                    .any(|m| m.name.as_bytes() == r.library)
            }) {
                return None;
            }
            host(sym, version)
        };
        let set = if let Some(tls) = self.tls_for(parent) {
            plans.link_with_prior_tls(
                prior,
                |sym, version| match version {
                    Some(r) => {
                        let m = self
                            .visible_records(parent)
                            .find(|m| m.name.as_bytes() == r.library)?;
                        tls.target(&m.name, *m.tls_versions.get(sym)?.get(r.version)?)
                    }
                    None => self
                        .visible_records(parent)
                        .find_map(|m| tls.target(&m.name, *m.tls.get(sym)?)),
                },
                checked_host,
            )?
        } else {
            plans.link_with_prior(prior, checked_host)?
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
        if self.host_policy.is_some() {
            return Err(OpenError::Stale);
        }
        self.stage_static_tls_versioned(root, catalog, host_deps, unversioned(host), mem)
    }
    pub fn stage_static_tls_bound(
        &mut self,
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        host: &HostBindings,
        mem: &mut AddressSpace,
    ) -> Result<(u64, StaticTls), OpenError> {
        self.check_host(host)?;
        let r = self.stage_static_tls_versioned(
            root,
            catalog,
            &host.dependencies(),
            |n, v| host.resolve(n, v),
            mem,
        )?;
        self.pin_host(host);
        Ok(r)
    }
    fn stage_static_tls_versioned(
        &mut self,
        root: &str,
        catalog: &BTreeMap<&str, &[u8]>,
        host_deps: &BTreeSet<&str>,
        host: impl FnMut(&[u8], Option<VersionRequirement<'_>>) -> Option<u64>,
        mem: &mut AddressSpace,
    ) -> Result<(u64, StaticTls), OpenError> {
        if !self.pending.is_empty()
            || !self.records.is_empty()
            || !self.failed.is_empty()
            || self.tls.is_some()
        {
            return Err(OpenError::Busy);
        }
        let plans = PreparedModules::prepare(root, catalog, self.next, host_deps)?;
        let (set, tls) = plans.link_static_tls_versioned(host)?;
        let Open::Staged(token) = self.publish(set, Some(tls.clone()), mem)? else {
            return Err(OpenError::Busy);
        };
        Ok((token, tls))
    }
    pub fn static_tls(&self) -> Option<&StaticTls> {
        self.tls.as_ref()
    }
    pub(super) fn tls_for(&self, token: Option<u64>) -> Option<&StaticTls> {
        self.tls.as_ref().or_else(|| {
            token.and_then(|t| {
                self.pending_index(t)
                    .and_then(|i| self.pending[..=i].iter().find_map(|p| p.tls.as_ref()))
            })
        })
    }
    fn publish(
        &mut self,
        set: ModuleSet<'_>,
        tls: Option<StaticTls>,
        mem: &mut AddressSpace,
    ) -> Result<Open, OpenError> {
        let parent = self.pending.last().map(|p| p.token);
        if set.modules().len() + self.visible_records(parent).count() + self.failed.len()
            > MAX_MODULES
        {
            return Err(OpenError::Limit);
        }
        let next = self
            .pending
            .last()
            .map(|p| p.next)
            .unwrap_or(self.next)
            .checked_add(STRIDE * (set.modules().len() as u64))
            .ok_or(OpenError::Limit)?;
        let token = self.serial.checked_add(1).ok_or(OpenError::Limit)?;
        // Cap retained names across the session, not separately per object.
        let mut syms = 0usize;
        let mut name_bytes = 0usize;
        for m in self.visible_records(parent) {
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
        let mut retained = self.visible_records(parent).map(|r| r.info.size).sum();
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
        self.pending.push(Pending {
            token,
            batches: vec![batch],
            root_name: set.root().name.to_owned(),
            records,
            next,
            init,
            cursor: 0,
            tls,
        });
        Ok(Open::Staged(token))
    }
    fn pending_index(&self, token: u64) -> Option<usize> {
        self.pending.iter().position(|p| p.token == token)
    }
    fn pending(&self, token: u64) -> Result<&Pending, OpenError> {
        self.pending
            .last()
            .filter(|p| p.token == token)
            .ok_or(OpenError::Stale)
    }
    fn visible_records(&self, token: Option<u64>) -> impl Iterator<Item = &Record> {
        let n = token
            .and_then(|t| self.pending_index(t))
            .map_or(0, |i| i + 1);
        self.records
            .iter()
            .chain(self.pending[..n].iter().flat_map(|p| p.records.iter()))
    }
    pub(super) fn pending_name_token(&self, token: u64, name: &str) -> Option<u64> {
        let n = self.pending_index(token)? + 1;
        self.pending[..n]
            .iter()
            .find(|p| p.records.iter().any(|m| m.name == name))
            .map(|p| p.token)
    }
    pub(super) fn pending_depth(&self) -> usize {
        self.pending.len()
    }
    pub(super) fn resolve_symbol(
        &self,
        token: Option<u64>,
        scope: Option<&str>,
        symbol: &[u8],
    ) -> Option<GuestSymbol> {
        let all = || self.visible_records(token);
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
        self.pending_index(token)?;
        self.pending.first().map(|p| p.root_name.as_str())
    }
    pub(super) fn validate_pending(&self, token: u64, mem: &AddressSpace) -> Result<(), OpenError> {
        let n = self.pending_index(token).ok_or(OpenError::Stale)? + 1;
        for p in &self.pending[..n] {
            for b in &p.batches {
                mem.validate_batch(b)?
            }
            for r in &p.records {
                r.info.validate_code(mem)?;
            }
        }
        Ok(())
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
        self.pending.last_mut().expect("checked").cursor += 1;
        Ok(())
    }
    pub fn commit(&mut self, token: u64, mem: &AddressSpace) -> Result<(), OpenError> {
        if self.next_initializer(token)?.is_some() {
            return Err(OpenError::NotInitialized);
        }
        self.validate(mem)?;
        self.validate_pending(token, mem)?;
        let p = self.pending.pop().expect("checked");
        if let Some(parent) = self.pending.last_mut() {
            // No externally visible publication until the outermost owner
            // has returned from all initializers. Descendants join its receipt.
            debug_assert!(p.tls.is_none());
            parent.next = p.next;
            parent.records.extend(p.records);
            parent.batches.extend(p.batches);
        } else {
            self.next = p.next;
            if self.root.is_none() {
                self.root = Some(p.root_name)
            }
            if p.tls.is_some() {
                self.tls = p.tls
            }
            self.records.extend(p.records);
            self.batches.extend(p.batches);
        }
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
        let mut all = Vec::with_capacity(extras.len() + p.batches.len());
        all.extend(p.batches.iter());
        all.extend_from_slice(extras);
        mem.remove_batches(&all)?;
        let p = self.pending.pop().expect("preflighted");
        if failed {
            if let Some(parent) = self.pending.last_mut() {
                parent.next = p.next
            } else {
                self.next = p.next
            }
            self.failed.extend(p.records.into_iter().map(|m| m.name));
        }
        Ok(())
    }
}
