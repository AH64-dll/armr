//! Guest LP64 libdl adapter. Every address is a checked guest address. The
//! caller verifies the actual import PC, dispatches and executes callbacks
//! outside the loader/map lock. No native host dynamic linker is used here.
use super::{
    handles::{DlError, Handles, OpenReply},
    runtime::inspect::PhdrSnapshot,
};
use armr_memory::{AddressSpace, MappingKey};
use std::collections::BTreeMap;
pub const ERROR_BYTES: usize = 256;
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Import {
    Open,
    Symbol,
    Close,
    Error,
    Address,
    Iterate,
}
pub enum Reply {
    Return(u64),
    Initializer {
        token: u64,
        pc: u64,
    },
    Iterate {
        callback: u64,
        data: u64,
        snapshot: PhdrSnapshot,
    },
}
struct ThreadTls {
    tp: u64,
    len: usize,
    key: MappingKey,
}
struct ErrorArea {
    address: u64,
    key: MappingKey,
    tls: Option<ThreadTls>,
}
fn overlaps(a: u64, n: usize, b: u64, m: usize) -> bool {
    a < b + m as u64 && b < a + n as u64
}
pub struct GuestLibDl {
    handles: Handles,
    error_area: BTreeMap<u32, ErrorArea>,
}
impl GuestLibDl {
    pub fn new(handles: Handles) -> Self {
        Self {
            handles,
            error_area: BTreeMap::new(),
        }
    }
    pub fn handles(&self) -> &Handles {
        &self.handles
    }
    /// Error storage is trusted caller-owned per-thread guest memory; pin its
    /// mapping identity until detach. It must not alias another thread's area.
    pub fn attach_thread(
        &mut self,
        tid: u32,
        address: u64,
        mem: &AddressSpace,
    ) -> Result<(), DlError> {
        self.attach(tid, address, None, mem)
    }
    /// The embedding owns the actual TP and mapping for the whole thread.
    /// Alias with any error buffer or another attached TLS block is refused.
    pub fn attach_thread_with_tls(
        &mut self,
        tid: u32,
        address: u64,
        tp: u64,
        mem: &AddressSpace,
    ) -> Result<(), DlError> {
        self.attach(tid, address, Some(tp), mem)
    }
    fn attach(
        &mut self,
        tid: u32,
        address: u64,
        tp: Option<u64>,
        mem: &AddressSpace,
    ) -> Result<(), DlError> {
        address
            .checked_add(ERROR_BYTES as u64)
            .ok_or(DlError::Storage)?;
        if address == 0
            || self.error_area.contains_key(&tid)
            || mem.check_write(address, ERROR_BYTES).is_err()
        {
            return Err(DlError::Storage);
        }
        let tls = match (self.handles.tls_template_for(tid), tp) {
            (Some(layout), Some(tp)) => {
                let len = layout.bytes().len();
                tp.checked_add(len as u64).ok_or(DlError::Storage)?;
                if tp == 0
                    || tp % layout.alignment() != 0
                    || mem.check_read(tp, len).is_err()
                    || mem.check_write(tp, len).is_err()
                    || overlaps(address, ERROR_BYTES, tp, len)
                {
                    return Err(DlError::Storage);
                }
                Some(ThreadTls {
                    tp,
                    len,
                    key: mem.mapping_key(tp, len).map_err(|_| DlError::Storage)?,
                })
            }
            (Some(layout), None) if layout.requires_copy() => return Err(DlError::Storage),
            (None, Some(_)) => return Err(DlError::Storage),
            _ => None,
        };
        for a in self.error_area.values() {
            if overlaps(address, ERROR_BYTES, a.address, ERROR_BYTES)
                || tls
                    .as_ref()
                    .is_some_and(|t| overlaps(t.tp, t.len, a.address, ERROR_BYTES))
                || a.tls.as_ref().is_some_and(|t| {
                    overlaps(address, ERROR_BYTES, t.tp, t.len)
                        || tls
                            .as_ref()
                            .is_some_and(|u| overlaps(u.tp, u.len, t.tp, t.len))
                })
            {
                return Err(DlError::Storage);
            }
        }
        let key = mem
            .mapping_key(address, ERROR_BYTES)
            .map_err(|_| DlError::Storage)?;
        self.handles.attach_thread(tid)?;
        self.error_area.insert(tid, ErrorArea { address, key, tls });
        Ok(())
    }
    pub fn detach_thread(&mut self, tid: u32) -> Result<(), DlError> {
        self.handles.detach_thread(tid)?;
        self.error_area.remove(&tid).ok_or(DlError::NoThread)?;
        Ok(())
    }
    fn area(&self, tid: u32, mem: &AddressSpace) -> Result<(u64, Option<u64>), DlError> {
        let a = self.error_area.get(&tid).ok_or(DlError::NoThread)?;
        if !a.key.matches(mem, a.address, ERROR_BYTES)
            || mem.check_write(a.address, ERROR_BYTES).is_err()
        {
            return Err(DlError::Storage);
        }
        if let Some(t) = &a.tls {
            if !t.key.matches(mem, t.tp, t.len)
                || mem.check_read(t.tp, t.len).is_err()
                || mem.check_write(t.tp, t.len).is_err()
            {
                return Err(DlError::Storage);
            }
        }
        Ok((a.address, a.tls.as_ref().map(|t| t.tp)))
    }
    pub fn dispatch(
        &mut self,
        tid: u32,
        call: Import,
        args: [u64; 2],
        catalog: &BTreeMap<&str, &[u8]>,
        mem: &mut AddressSpace,
    ) -> Result<Reply, DlError> {
        let (area, tp) = self.area(tid, mem)?;
        match call {
            Import::Open => {
                let name = if args[0] == 0 {
                    Ok(None)
                } else {
                    guest_string(mem, args[0]).map(Some)
                };
                let previous_depth = self.handles.registry().pending_depth();
                let result = match (name, u32::try_from(args[1])) {
                    (Err(e), _) => Err(e),
                    (Ok(_), Err(_)) => Err(DlError::Flags),
                    (Ok(n), Ok(flags)) => self.handles.open(tid, n.as_deref(), flags, catalog, mem),
                };
                if self.handles.registry().pending_depth() > previous_depth && result.is_err() {
                    return Err(DlError::Storage);
                }
                self.open_result(tid, result)
            }
            Import::Symbol => {
                let r = guest_string(mem, args[1])
                    .and_then(|name| self.handles.symbol_for(tid, args[0], &name, tp, mem));
                self.value(tid, r, 0)
            }
            Import::Close => {
                let r = self.handles.close(tid, args[0], mem).map(|()| 0);
                self.value(tid, r, u64::MAX)
            }
            Import::Error => {
                let err = self.handles.take_error(tid)?;
                let Some(msg) = err else {
                    return Ok(Reply::Return(0));
                };
                let mut buffer = [0; ERROR_BYTES];
                if msg.len() >= buffer.len() {
                    return Err(DlError::Storage);
                }
                buffer[..msg.len()].copy_from_slice(msg.as_bytes());
                mem.write(area, &buffer).map_err(|_| DlError::Storage)?;
                Ok(Reply::Return(area))
            }
            Import::Address => {
                let ret = self
                    .handles
                    .dladdr(tid, mem, args[0], args[1])
                    .map(u64::from);
                self.value(tid, ret, 0)
            }
            Import::Iterate => {
                if !self.handles.callback_allowed(tid, mem, args[0])? {
                    return Err(DlError::Guest);
                }
                let snapshot = self.handles.snapshot_for(tid, tp, mem)?;
                Ok(Reply::Iterate {
                    callback: args[0],
                    data: args[1],
                    snapshot,
                })
            }
        }
    }
    pub fn start_initializers(
        &mut self,
        tid: u32,
        token: u64,
        mem: &AddressSpace,
    ) -> Result<Reply, DlError> {
        self.area(tid, mem)?;
        match self.handles.start_initializers(tid, token, mem)? {
            OpenReply::Handle(0) => Ok(Reply::Return(0)),
            OpenReply::Handle(_) => Err(DlError::Guest),
            OpenReply::CallInitializer { token, address } => {
                Ok(Reply::Initializer { token, pc: address })
            }
        }
    }
    /// Only called by trusted scheduler after actual balanced guest return.
    pub fn initializer_returned(
        &mut self,
        tid: u32,
        token: u64,
        pc: u64,
        mem: &AddressSpace,
    ) -> Result<Reply, DlError> {
        self.area(tid, mem)?;
        let r = self.handles.initializer_returned(tid, token, pc, mem);
        // Unlike a normal open failure, a broken initialization receipt must
        // not be converted to success/zero. Caller owns fail/discard decision.
        match r? {
            OpenReply::Handle(h) => Ok(Reply::Return(h)),
            OpenReply::CallInitializer { token, address } => {
                Ok(Reply::Initializer { token, pc: address })
            }
        }
    }
    pub fn fail_initializer(
        &mut self,
        tid: u32,
        token: u64,
        mem: &mut AddressSpace,
    ) -> Result<(), DlError> {
        self.handles.fail_initializer(tid, token, mem)
    }
    pub fn discard_for_exit(&mut self, mem: &mut AddressSpace) -> Result<usize, DlError> {
        if !self.error_area.is_empty() {
            return Err(DlError::Busy);
        }
        self.handles.discard_for_exit(mem)
    }
    fn open_result(
        &mut self,
        tid: u32,
        result: Result<OpenReply, DlError>,
    ) -> Result<Reply, DlError> {
        match result {
            Ok(OpenReply::Handle(h)) => Ok(Reply::Return(h)),
            Ok(OpenReply::CallInitializer { token, address }) => {
                Ok(Reply::Initializer { token, pc: address })
            }
            Err(e) => self.value(tid, Err(e), 0),
        }
    }
    fn value(
        &mut self,
        tid: u32,
        result: Result<u64, DlError>,
        failure: u64,
    ) -> Result<Reply, DlError> {
        match result {
            Ok(v) => Ok(Reply::Return(v)),
            // Stale guest handles are normal dlerrors. Invalid internal storage
            // is a runtime failure rather than pretending the operation worked.
            Err(e @ (DlError::Storage | DlError::NoThread)) => Err(e),
            Err(e) => {
                self.handles.set_error(tid, e)?;
                Ok(Reply::Return(failure))
            }
        }
    }
}
fn guest_string(mem: &AddressSpace, at: u64) -> Result<Vec<u8>, DlError> {
    if at == 0 {
        return Err(DlError::Name);
    }
    let mut out = Vec::new();
    for i in 0..=4096u64 {
        let mut b = [0];
        mem.read(at.checked_add(i).ok_or(DlError::Name)?, &mut b)
            .map_err(|_| DlError::Name)?;
        if b[0] == 0 {
            return Ok(out);
        }
        if i == 4096 {
            return Err(DlError::Name);
        }
        out.push(b[0]);
    }
    Err(DlError::Name)
}
