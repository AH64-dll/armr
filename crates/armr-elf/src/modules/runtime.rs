//! Transactional guest module registry. Module and host library names are
//! matched only against the owning session's explicit in-memory catalog.
use super::{filename, ModuleError, PreparedModules, MAX_MODULES, STRIDE};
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
struct Record {
    name: String,
    exports: BTreeMap<Vec<u8>, u64>,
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
}
pub struct Registry {
    records: Vec<Record>,
    root: Option<String>,
    batches: Vec<Batch>,
    next: u64,
    serial: u64,
    pending: Option<Pending>,
}
impl Registry {
    pub fn new(first_base: u64) -> Result<Self, OpenError> {
        if first_base == 0 || first_base % 4096 != 0 {
            return Err(OpenError::Map(Fault::Invalid));
        }
        Ok(Self {
            records: Vec::new(),
            root: None,
            batches: Vec::new(),
            next: first_base,
            serial: 0,
            pending: None,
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
        for b in &self.batches {
            mem.validate_batch(b)?;
        }
        if self.records.iter().any(|m| m.name == root) {
            return Ok(Open::Existing);
        }
        let mut already = host_deps.clone();
        already.extend(self.records.iter().map(|m| m.name.as_str()));
        let plans = PreparedModules::prepare(root, catalog, self.next, &already)?;
        let set = plans.link_with_prior(
            |sym| {
                self.records
                    .iter()
                    .find_map(|m| m.exports.get(sym).copied())
            },
            host,
        )?;
        if set.modules().len() + self.records.len() > MAX_MODULES {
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
            records.push(Record {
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
        });
        Ok(Open::Staged(token))
    }
    fn pending(&self, token: u64) -> Result<&Pending, OpenError> {
        self.pending
            .as_ref()
            .filter(|p| p.token == token)
            .ok_or(OpenError::Stale)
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
        self.records.extend(p.records);
        self.batches.push(p.batch);
        Ok(())
    }
    /// Roll back these mappings, not arbitrary side effects of guest code. If a
    /// constructor faulted after making external edits, discard the whole process.
    pub fn rollback(&mut self, token: u64, mem: &mut AddressSpace) -> Result<(), OpenError> {
        mem.remove_batch(&self.pending(token)?.batch)?;
        self.pending = None;
        Ok(())
    }
}
