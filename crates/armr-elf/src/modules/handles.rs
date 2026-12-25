//! Guest libdl handle lifecycle. Host names and bytes are explicitly provided by
//! the embedding session; guest path strings never access the host filesystem.
pub use super::host::HostLibraries;
use super::{
    filename,
    host::{Error as HostError, HostBindings},
    runtime::{GuestSymbol, Open, OpenError, Registry},
    static_tls::StaticTls,
    ModuleError,
};
use armr_memory::{batch::Batch, AddressSpace, Permissions};
use std::collections::BTreeMap;
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum DlError {
    NoThread,
    Flags,
    Name,
    Missing,
    Capacity,
    Busy,
    Stale,
    WrongOwner,
    Guest,
    Storage,
}
impl DlError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoThread => "dynamic loader: thread is not attached",
            Self::Flags => "dlopen: unsupported flags",
            Self::Name => "dynamic loader: invalid name",
            Self::Missing => "dynamic loader: object or symbol not found",
            Self::Capacity => "dynamic loader: resource limit",
            Self::Busy => "dynamic loader: initialization in progress",
            Self::Stale => "dynamic loader: stale or unknown handle",
            Self::WrongOwner => "dynamic loader: not transaction owner",
            Self::Guest => "dynamic loader: module or initializer rejected",
            Self::Storage => "dynamic loader: mapping unavailable",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    Global,
    Guest(String),
    Host(String),
}
#[derive(Debug, PartialEq, Eq)]
pub enum OpenReply {
    Handle(u64),
    CallInitializer { token: u64, address: u64 },
}
struct Slot {
    scope: Scope,
    references: u32,
    map: Batch,
    provisional: Option<(u32, u64)>,
}
struct Work {
    tid: u32,
    token: u64,
    handle: Option<u64>,
}
pub struct Handles {
    registry: Registry,
    host: HostBindings,
    slots: BTreeMap<u64, Slot>,
    ids: BTreeMap<Scope, u64>,
    errors: BTreeMap<u32, Option<DlError>>,
    work: Vec<Work>,
    next: u64,
    limit: usize,
    end: u64,
}
fn host_error(e: HostError) -> DlError {
    match e {
        HostError::Limit => DlError::Capacity,
        HostError::Missing => DlError::Missing,
        HostError::Invalid => DlError::Name,
    }
}
fn stage_error(e: OpenError) -> DlError {
    match e {
        OpenError::Busy => DlError::Busy,
        OpenError::Stale => DlError::Stale,
        OpenError::Limit
        | OpenError::Elf(ModuleError::Limit)
        | OpenError::Map(armr_memory::Fault::Limit | armr_memory::Fault::Exhausted) => {
            DlError::Capacity
        }
        OpenError::Elf(ModuleError::Missing(_)) => DlError::Missing,
        _ => DlError::Guest,
    }
}
fn base_name(input: &[u8]) -> Result<&str, DlError> {
    if input.is_empty() || input.len() > 4096 || input.iter().any(|b| matches!(b, 0 | b'\\' | b':'))
    {
        return Err(DlError::Name);
    }
    let s = std::str::from_utf8(input).map_err(|_| DlError::Name)?;
    if s.split('/').any(|p| p == "." || p == "..") {
        return Err(DlError::Name);
    }
    filename(s.rsplit('/').next().unwrap_or("").as_bytes()).map_err(|_| DlError::Name)
}
impl Handles {
    /// Reserve a private, non-overlapping handle-address range. A closed slot is
    /// never recycled, preventing an old guest handle from opening a different object.
    pub fn new(
        registry: Registry,
        host: HostLibraries,
        base: u64,
        capacity: usize,
        span: u64,
    ) -> Result<Self, DlError> {
        Self::new_bound(
            registry,
            HostBindings::new(host).map_err(host_error)?,
            base,
            capacity,
            span,
        )
    }
    pub fn new_bound(
        registry: Registry,
        host: HostBindings,
        base: u64,
        capacity: usize,
        span: u64,
    ) -> Result<Self, DlError> {
        if registry.has_pending() || registry.committed_names().next().is_none() {
            return Err(DlError::Capacity);
        }
        Self::configured(registry, host, base, capacity, span, Vec::new())
    }
    /// Construct an initial graph loader with one trusted owner. The root and
    /// dependencies have been mapped but their constructors have not run.
    pub fn new_startup(
        registry: Registry,
        token: u64,
        tid: u32,
        host: HostLibraries,
        base: u64,
        capacity: usize,
        span: u64,
    ) -> Result<Self, DlError> {
        Self::new_startup_bound(
            registry,
            token,
            tid,
            HostBindings::new(host).map_err(host_error)?,
            base,
            capacity,
            span,
        )
    }
    pub fn new_startup_bound(
        registry: Registry,
        token: u64,
        tid: u32,
        host: HostBindings,
        base: u64,
        capacity: usize,
        span: u64,
    ) -> Result<Self, DlError> {
        if tid == 0
            || registry.committed_names().next().is_some()
            || registry.startup_root(token).is_none()
        {
            return Err(DlError::Guest);
        }
        Self::configured(
            registry,
            host,
            base,
            capacity,
            span,
            vec![Work {
                tid,
                token,
                handle: None,
            }],
        )
    }
    fn configured(
        registry: Registry,
        host: HostBindings,
        base: u64,
        capacity: usize,
        span: u64,
        work: Vec<Work>,
    ) -> Result<Self, DlError> {
        if base == 0
            || base % 16 != 0
            || capacity == 0
            || capacity > 4096
            || span < 16
            || span % 16 != 0
        {
            return Err(DlError::Capacity);
        }
        let end = base.checked_add(span).ok_or(DlError::Capacity)?;
        registry.check_host(&host).map_err(|_| DlError::Stale)?;
        Ok(Self {
            registry,
            host,
            slots: BTreeMap::new(),
            ids: BTreeMap::new(),
            errors: BTreeMap::new(),
            work,
            next: base,
            limit: capacity,
            end,
        })
    }
    pub fn registry(&self) -> &Registry {
        &self.registry
    }
    fn owner_token(&self, tid: u32) -> Result<Option<u64>, DlError> {
        if !self.errors.contains_key(&tid) {
            return Err(DlError::NoThread);
        }
        Ok(self.work.last().filter(|w| w.tid == tid).map(|w| w.token))
    }
    pub fn phdr_snapshot(
        &self,
        tid: u32,
        mem: &AddressSpace,
    ) -> Result<super::runtime::inspect::PhdrSnapshot, DlError> {
        self.snapshot_for(tid, None, mem)
    }
    pub(super) fn snapshot_for(
        &self,
        tid: u32,
        tp: Option<u64>,
        mem: &AddressSpace,
    ) -> Result<super::runtime::inspect::PhdrSnapshot, DlError> {
        self.registry
            .phdr_snapshot_for(self.owner_token(tid)?, tp, mem)
            .map_err(|_| DlError::Storage)
    }
    pub fn dladdr(
        &self,
        tid: u32,
        mem: &mut AddressSpace,
        pc: u64,
        out: u64,
    ) -> Result<bool, DlError> {
        self.registry
            .dladdr_for(self.owner_token(tid)?, mem, pc, out)
            .map_err(|_| DlError::Guest)
    }
    /// A fresh exact-origin code map for a single scheduler owner. While a
    /// constructor transaction is pending, its code is included only for that
    /// owner. Do not hand an owner-scoped snapshot to a different guest thread.
    pub fn code_map(
        &self,
        tid: u32,
        mem: &AddressSpace,
    ) -> Result<super::catalog::CodeMap, DlError> {
        self.registry
            .code_map_for(self.owner_token(tid)?, mem)
            .map_err(|_| DlError::Storage)
    }
    pub fn callback_allowed(&self, tid: u32, mem: &AddressSpace, pc: u64) -> Result<bool, DlError> {
        self.registry
            .callback_for(self.owner_token(tid)?, mem, pc)
            .map_err(|_| DlError::Storage)
    }
    pub(super) fn tls_template_for(&self, tid: u32) -> Option<&StaticTls> {
        let token = self.work.last().filter(|w| w.tid == tid).map(|w| w.token);
        self.registry.tls_for(token)
    }
    pub fn attach_thread(&mut self, tid: u32) -> Result<(), DlError> {
        if self
            .work
            .first()
            .is_some_and(|w| w.handle.is_none() && w.tid != tid)
        {
            return Err(DlError::Busy);
        }
        if tid == 0 || self.errors.contains_key(&tid) {
            return Err(DlError::NoThread);
        }
        if self.errors.len() >= 1024 {
            return Err(DlError::Capacity);
        }
        self.errors.insert(tid, None);
        Ok(())
    }
    pub fn detach_thread(&mut self, tid: u32) -> Result<(), DlError> {
        if self.work.iter().any(|w| w.tid == tid) {
            return Err(DlError::Busy);
        }
        self.errors
            .remove(&tid)
            .map(|_| ())
            .ok_or(DlError::NoThread)
    }
    pub(super) fn set_error(&mut self, tid: u32, error: DlError) -> Result<(), DlError> {
        let slot = self.errors.get_mut(&tid).ok_or(DlError::NoThread)?;
        *slot = Some(error);
        Ok(())
    }
    fn checked<T>(
        &mut self,
        tid: u32,
        f: impl FnOnce(&mut Self) -> Result<T, DlError>,
    ) -> Result<T, DlError> {
        if !self.errors.contains_key(&tid) {
            return Err(DlError::NoThread);
        }
        let val = f(self);
        if let Err(e) = val {
            self.errors.insert(tid, Some(e));
        }
        val
    }
    /// Consume the calling thread's previous error. ABI adapters copy the
    /// returned bounded static message into that thread's guest error buffer.
    pub fn take_error(&mut self, tid: u32) -> Result<Option<&'static str>, DlError> {
        Ok(self
            .errors
            .get_mut(&tid)
            .ok_or(DlError::NoThread)?
            .take()
            .map(DlError::message))
    }
    fn reserve(&mut self, scope: Scope, mem: &mut AddressSpace) -> Result<(u64, Slot), DlError> {
        if self.slots.len() >= self.limit {
            return Err(DlError::Capacity);
        }
        let next = self
            .next
            .checked_add(16)
            .filter(|&a| a <= self.end)
            .ok_or(DlError::Capacity)?;
        let mut temp = AddressSpace::new(16, 1);
        temp.map(self.next, 16, Permissions::R, &[])
            .map_err(|_| DlError::Storage)?;
        let receipt = mem.install_batch(temp).map_err(|_| DlError::Storage)?;
        let at = self.next;
        self.next = next;
        Ok((
            at,
            Slot {
                scope,
                references: 1,
                map: receipt,
                provisional: None,
            },
        ))
    }
    fn publish(&mut self, h: u64, s: Slot) -> OpenReply {
        self.ids.insert(s.scope.clone(), h);
        self.slots.insert(h, s);
        OpenReply::Handle(h)
    }
    pub fn open<'a>(
        &mut self,
        tid: u32,
        name: Option<&[u8]>,
        flags: u32,
        catalog: &BTreeMap<&'a str, &'a [u8]>,
        mem: &mut AddressSpace,
    ) -> Result<OpenReply, DlError> {
        self.checked(tid, |d| {
            if !matches!(flags, 1 | 2) {
                return Err(DlError::Flags);
            }
            d.registry.validate(mem).map_err(|_| DlError::Stale)?;
            let mut fresh = false;
            let mut provisional = None;
            let scope = if let Some(raw) = name {
                let n = base_name(raw)?;
                if d.registry.committed_names().any(|v| v == n) {
                    Scope::Guest(n.to_owned())
                } else if let Some((owner, top, token)) = d.work.last().and_then(|w| {
                    d.registry
                        .pending_name_token(w.token, n)
                        .map(|t| (w.tid, w.token, t))
                }) {
                    if owner != tid {
                        return Err(DlError::Busy);
                    }
                    d.registry
                        .validate_pending(top, mem)
                        .map_err(|_| DlError::Stale)?;
                    provisional = Some((tid, token));
                    Scope::Guest(n.to_owned())
                } else if catalog.contains_key(n) {
                    fresh = true;
                    Scope::Guest(n.to_owned())
                } else if !raw.contains(&b'/') && d.host.library(n).is_some() {
                    Scope::Host(n.to_owned())
                } else {
                    return Err(DlError::Missing);
                }
            } else {
                Scope::Global
            };
            if let Some(&h) = d.ids.get(&scope) {
                let s = d.slots.get_mut(&h).ok_or(DlError::Stale)?;
                if s.provisional.is_some_and(|(owner, _)| owner != tid) {
                    return Err(DlError::Busy);
                }
                mem.validate_batch(&s.map).map_err(|_| DlError::Stale)?;
                s.references = s.references.checked_add(1).ok_or(DlError::Capacity)?;
                return Ok(OpenReply::Handle(h));
            }
            if fresh && d.work.last().is_some_and(|w| w.tid != tid) {
                return Err(DlError::Busy);
            }
            let (h, mut s) = d.reserve(scope, mem)?;
            if !fresh {
                s.provisional = provisional;
                return Ok(d.publish(h, s));
            }
            let Scope::Guest(ref n) = s.scope else {
                unreachable!()
            };
            let staged = if let Some(parent) = d.work.last().map(|w| w.token) {
                d.registry.stage_nested(parent, n, catalog, &d.host, mem)
            } else {
                d.registry.stage_bound(n, catalog, &d.host, mem)
            };
            let token = match staged {
                Ok(Open::Staged(t)) => t,
                Err(e) => {
                    mem.remove_batch(&s.map).map_err(|_| DlError::Storage)?;
                    return Err(stage_error(e));
                }
                Ok(Open::Existing) => {
                    mem.remove_batch(&s.map).map_err(|_| DlError::Storage)?;
                    return Err(DlError::Stale);
                }
            };
            d.work.push(Work {
                tid,
                token,
                handle: Some(h),
            });
            // Hold one unpublished outer-call reference. Same-owner constructor
            // re-entry may obtain this handle and increment its own reference;
            // no other thread can use it until all initializers complete.
            s.provisional = Some((tid, token));
            d.publish(h, s);
            d.advance(token, mem)
        })
    }
    fn advance(&mut self, token: u64, mem: &AddressSpace) -> Result<OpenReply, DlError> {
        if let Some(address) = self
            .registry
            .next_initializer(token)
            .map_err(|_| DlError::Stale)?
        {
            return Ok(OpenReply::CallInitializer { token, address });
        }
        let w = self.work.last().ok_or(DlError::Stale)?;
        for s in self
            .slots
            .values()
            .filter(|s| s.provisional == Some((w.tid, token)))
        {
            mem.validate_batch(&s.map).map_err(|_| DlError::Stale)?;
        }
        self.registry
            .commit(token, mem)
            .map_err(|_| DlError::Guest)?;
        let w = self.work.pop().expect("commit checked");
        let parent = self.work.last().map(|p| (p.tid, p.token));
        for s in self
            .slots
            .values_mut()
            .filter(|s| s.provisional == Some((w.tid, token)))
        {
            s.provisional = parent;
        }
        Ok(OpenReply::Handle(w.handle.unwrap_or(0)))
    }
    fn owner(&self, tid: u32, t: u64) -> Result<(), DlError> {
        let w = self
            .work
            .last()
            .filter(|w| w.token == t)
            .ok_or(DlError::Stale)?;
        if w.tid != tid {
            return Err(DlError::WrongOwner);
        }
        Ok(())
    }
    /// Begin/finish initial graph startup. Return Handle(0) is a trusted
    /// startup completion sentinel, never an issued guest dlopen handle.
    pub fn start_initializers(
        &mut self,
        tid: u32,
        token: u64,
        mem: &AddressSpace,
    ) -> Result<OpenReply, DlError> {
        self.checked(tid, |d| {
            d.owner(tid, token)?;
            if d.work.last().is_none_or(|w| w.handle.is_some()) {
                return Err(DlError::Stale);
            }
            d.advance(token, mem)
        })
    }
    /// The trusted processor owner supplies the address only after a real balanced return.
    pub fn initializer_returned(
        &mut self,
        tid: u32,
        token: u64,
        pc: u64,
        mem: &AddressSpace,
    ) -> Result<OpenReply, DlError> {
        self.checked(tid, |d| {
            d.owner(tid, token)?;
            d.registry
                .initializer_returned(token, pc)
                .map_err(|_| DlError::Guest)?;
            d.advance(token, mem)
        })
    }
    pub fn abort(&mut self, tid: u32, token: u64, mem: &mut AddressSpace) -> Result<(), DlError> {
        self.cancel_work(tid, token, false, mem)
    }
    /// Real initializer faults quarantine the staged graph and consume its
    /// guest address range. Do not retry arbitrary constructor side effects.
    pub fn fail_initializer(
        &mut self,
        tid: u32,
        token: u64,
        mem: &mut AddressSpace,
    ) -> Result<(), DlError> {
        self.cancel_work(tid, token, true, mem)?;
        self.errors.insert(tid, Some(DlError::Guest));
        Ok(())
    }
    fn cancel_work(
        &mut self,
        tid: u32,
        token: u64,
        failed: bool,
        mem: &mut AddressSpace,
    ) -> Result<(), DlError> {
        self.checked(tid, |d| {
            d.owner(tid, token)?;
            let pending: Vec<_> = d
                .slots
                .iter()
                .filter_map(|(&h, s)| (s.provisional == Some((tid, token))).then_some(h))
                .collect();
            let batches: Vec<_> = pending.iter().map(|h| &d.slots[h].map).collect();
            d.registry
                .finish_abort(token, &batches, failed, mem)
                .map_err(|_| DlError::Storage)?;
            for h in pending {
                let s = d.slots.remove(&h).expect("preflighted");
                d.ids.remove(&s.scope);
            }
            d.work.pop();
            Ok(())
        })
    }
    /// Reclaim every handle exactly once after all guest threads and
    /// introspection callbacks have stopped. Initializers cannot be running.
    pub fn discard_for_exit(&mut self, mem: &mut AddressSpace) -> Result<usize, DlError> {
        if !self.work.is_empty() {
            return Err(DlError::Busy);
        }
        let count = self.slots.len();
        let all: Vec<_> = self.slots.values().map(|s| &s.map).collect();
        mem.remove_batches(&all).map_err(|_| DlError::Storage)?;
        self.slots.clear();
        self.ids.clear();
        Ok(count)
    }
    pub fn symbol(
        &mut self,
        tid: u32,
        h: u64,
        symbol: &[u8],
        mem: &AddressSpace,
    ) -> Result<u64, DlError> {
        self.symbol_for(tid, h, symbol, None, mem)
    }
    pub(super) fn symbol_for(
        &mut self,
        tid: u32,
        h: u64,
        symbol: &[u8],
        tp: Option<u64>,
        mem: &AddressSpace,
    ) -> Result<u64, DlError> {
        self.checked(tid, |d| {
            if symbol.is_empty() || symbol.len() > 65535 || symbol.contains(&0) {
                return Err(DlError::Name);
            }
            let s = d.slots.get(&h).ok_or(DlError::Stale)?;
            if s.provisional.is_some_and(|(owner, _)| owner != tid) {
                return Err(DlError::Busy);
            }
            if d.work
                .iter()
                .any(|w| w.handle == Some(h) && s.references == 1)
            {
                return Err(DlError::Stale);
            }
            mem.validate_batch(&s.map).map_err(|_| DlError::Stale)?;
            d.registry.validate(mem).map_err(|_| DlError::Stale)?;
            let owner_token = d.work.last().filter(|w| w.tid == tid).map(|w| w.token);
            if let Some(token) = owner_token {
                d.registry
                    .validate_pending(token, mem)
                    .map_err(|_| DlError::Stale)?;
            }
            let guest_value = |sym: GuestSymbol| match sym {
                GuestSymbol::Address(a) => Some(a),
                GuestSymbol::Tls(t) => {
                    let addr = tp?.checked_add(t.addr)?;
                    (mem.check_read(addr, 1).is_ok() && mem.check_write(addr, 1).is_ok())
                        .then_some(addr)
                }
            };
            let found = match &s.scope {
                Scope::Global => match d.registry.resolve_symbol(owner_token, None, symbol) {
                    Some(v) => guest_value(v),
                    None => d.host.resolve(symbol, None),
                },
                Scope::Guest(n) => d
                    .registry
                    .resolve_symbol(owner_token, Some(n), symbol)
                    .and_then(guest_value),
                Scope::Host(n) => d.host.library(n).and_then(|lib| lib.get(symbol).copied()),
            };
            found.ok_or(DlError::Missing)
        })
    }
    /// Closing the last reference releases only the handle. As on the C++
    /// reference, initialized guest images live until process teardown.
    pub fn close(&mut self, tid: u32, h: u64, mem: &mut AddressSpace) -> Result<(), DlError> {
        self.checked(tid, |d| {
            let slot = d.slots.get_mut(&h).ok_or(DlError::Stale)?;
            if slot.provisional.is_some_and(|(owner, _)| owner != tid) {
                return Err(DlError::Busy);
            }
            if d.work
                .iter()
                .any(|w| w.handle == Some(h) && slot.references == 1)
            {
                return Err(DlError::Stale);
            }
            mem.validate_batch(&slot.map).map_err(|_| DlError::Stale)?;
            if slot.references > 1 {
                slot.references -= 1;
                return Ok(());
            }
            mem.remove_batch(&slot.map).map_err(|_| DlError::Storage)?;
            d.ids.remove(&slot.scope);
            d.slots.remove(&h);
            Ok(())
        })
    }
}
