//! Android libdl. Module metadata and handles live in guest storage.
//! Snapshot iterations and publish initializer ownership before reentry.
use crate::{
    abi::elf_abi::Services,
    elf::{safe, Image},
    Call, Host, Outcome,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};
type Result<T> = std::result::Result<T, String>;
#[derive(Clone, PartialEq, Eq)]
enum Scope {
    Global,
    Guest(u64),
    System(String),
}
#[derive(Clone)]
struct Record {
    image: Arc<Image>,
    name: u64,
    headers: u64,
}
#[derive(Default)]
struct State {
    services: Option<Services>,
    allowed: BTreeSet<String>,
    handles: BTreeMap<u64, (Scope, usize)>,
    errors: BTreeMap<u32, (u64, bool)>,
    records: Vec<Record>,
    owners: BTreeMap<u64, u32>,
    failed: BTreeSet<u64>,
    bytes: usize,
    iterations: usize,
    closed: bool,
}
#[derive(Default)]
pub struct Loader(Mutex<State>);
fn metadata(h: &Host, data: &[u8]) -> Result<u64> {
    let size = data.len().next_multiple_of(16);
    let p = h
        .allocate(size as u64, false)
        .ok_or("ELF metadata allocation failed")?;
    if !h.write(p, data)
        || h.heap()
            .ok_or("missing heap")?
            .write()
            .protect(p, size, 1, true)
            .is_err()
    {
        h.release(p);
        return Err("ELF metadata staging failed".into());
    }
    Ok(p)
}
impl State {
    fn visible(&self, m: &Image, tid: u32) -> bool {
        !self.failed.contains(&m.base) && self.owners.get(&m.base).is_none_or(|&owner| owner == tid)
    }
    fn stage(&mut self, h: &Host, modules: &[Arc<Image>]) -> Result<()> {
        let mut size = self.bytes;
        let mut staged = Vec::new();
        let mut allocated = Vec::new();
        let result = (|| {
            for m in modules {
                let mut text = m.name.as_bytes().to_vec();
                text.push(0);
                size += text.len().next_multiple_of(16) + m.headers.len().next_multiple_of(16);
                if size > 4 << 20 {
                    return Err("dynamic-loader iteration metadata exceeds its limit".into());
                }
                let name = metadata(h, &text)?;
                allocated.push(name);
                let headers = metadata(h, &m.headers)?;
                allocated.push(headers);
                staged.push(Record {
                    image: m.clone(),
                    name,
                    headers,
                });
            }
            Ok(())
        })();
        if result.is_err() {
            for p in allocated {
                h.release(p);
            }
            return result;
        }
        self.records.extend(staged);
        self.bytes = size;
        Ok(())
    }
    fn handle(&mut self, h: &Host, scope: Scope) -> Result<u64> {
        for (&p, (s, n)) in &mut self.handles {
            if *s == scope {
                *n = n.checked_add(1).ok_or("dlopen reference count overflow")?;
                return Ok(p);
            }
        }
        let p = h
            .allocate(16, true)
            .ok_or("dlopen handle allocation failed")?;
        self.handles.insert(p, (scope, 1));
        Ok(p)
    }
    fn close(&mut self, h: &Host, p: u64) -> Result<u64> {
        let (_, n) = self
            .handles
            .get_mut(&p)
            .ok_or("dlclose handle is not owned")?;
        if *n > 1 {
            *n -= 1;
        } else {
            if !h.release(p) {
                return Err("dlclose handle release failed".into());
            }
            self.handles.remove(&p);
        }
        Ok(0)
    }
    fn error(&mut self, h: &Host, tid: u32, msg: &str) -> Result<()> {
        let (p, pending) = self.errors.entry(tid).or_default();
        if *p == 0 {
            *p = h.allocate(256, true).ok_or("dlerror allocation failed")?
        }
        let mut bytes = [0; 256];
        let n = msg.len().min(255);
        bytes[..n].copy_from_slice(&msg.as_bytes()[..n]);
        if !h.write(*p, &bytes) {
            return Err("dlerror guest buffer is unwritable".into());
        }
        *pending = true;
        Ok(())
    }
    fn lookup(&self, tid: u32, p: u64, name: &[u8]) -> Result<u64> {
        let services = self.services.ok_or("dlsym runtime unavailable")?;
        let address = match p {
            0 => self.global(tid, name, services),
            u64::MAX => services.resolve(name),
            _ => match &self.handles.get(&p).ok_or("dlsym handle is not owned")?.0 {
                Scope::Global => self.global(tid, name, services),
                // Declaration of a system SONAME is not an open-ended symbol
                // namespace. For the new ES3 alias intersect the API-24 NDK
                // guest stub exports with the actually registered bridges.
                Scope::System(lib) if lib == "libGLESv3.so" => {
                    include_bytes!("dl_gles3_symbols.txt")
                        .split(|&b| b == b'\n')
                        .any(|entry| !entry.is_empty() && entry == name)
                        .then(|| services.resolve(name))
                        .flatten()
                }
                Scope::System(_) => services.resolve(name),
                Scope::Guest(base) => self
                    .records
                    .iter()
                    .find(|r| r.image.base == *base && self.visible(&r.image, tid))
                    .and_then(|r| r.image.export(name)),
            },
        };
        address.ok_or_else(|| "dlsym symbol is unavailable in scope".into())
    }
    fn global(&self, tid: u32, name: &[u8], services: Services) -> Option<u64> {
        self.records
            .iter()
            .filter(|r| self.visible(&r.image, tid))
            .find_map(|r| r.image.export(name))
            .or_else(|| services.resolve(name))
    }
    fn address(&self, h: &Host, tid: u32, a: u64, out: u64) -> Result<u64> {
        let record = self
            .records
            .iter()
            .find(|r| self.visible(&r.image, tid) && r.image.offset(a, 1, 0).is_some());
        let mut info = [0; 32];
        if let Some(r) = record {
            info[..8].copy_from_slice(&r.name.to_le_bytes());
            info[8..16].copy_from_slice(&r.image.bias.to_le_bytes());
        }
        if out == 0 || !h.write(out, &info) {
            return Err("dladdr info write failed".into());
        }
        Ok(record.is_some().into())
    }
}
impl Loader {
    pub fn attach(&self, h: &Host, services: Services, allowed: BTreeSet<String>) -> Result<()> {
        let mut s = self.0.lock().unwrap();
        if s.closed || s.services.is_some() {
            return Err("dynamic loader already attached".into());
        }
        let g = services.graph().read().unwrap();
        let root = g.root.as_ref().ok_or("no root module")?;
        let images = std::iter::once(root)
            .chain(g.order.iter().filter(|m| m.base != root.base))
            .cloned()
            .collect::<Vec<_>>();
        s.stage(h, &images)?;
        s.allowed = allowed;
        s.services = Some(services);
        Ok(())
    }
    pub fn control(&self, h: &Host, op: u32) -> Result<usize> {
        let mut s = self.0.lock().unwrap();
        if op == 0 {
            return Ok(s.handles.len());
        }
        if s.closed {
            return Err("dynamic loader already shut down".into());
        }
        if !s.owners.is_empty() || s.iterations != 0 {
            return Err(if op == 1 {
                "dynamic loader has active module work"
            } else {
                "dynamic loader has active module initializers or iterations"
            }
            .into());
        }
        if op == 1 {
            let count = s.handles.len();
            while let Some((&p, _)) = s.handles.first_key_value() {
                if !h.release(p) {
                    return Err("cannot release dlopen handle".into());
                }
                s.handles.remove(&p);
            }
            return Ok(count);
        }
        if !s.handles.is_empty() {
            return Err("dynamic loader has open handles".into());
        }
        for &(p, _) in s.errors.values() {
            if !h.release(p) {
                return Err("cannot release dlerror buffer".into());
            }
        }
        for r in &s.records {
            if !h.release(r.headers) || !h.release(r.name) {
                return Err("cannot release ELF metadata".into());
            }
        }
        s.records.clear();
        s.services = None;
        s.closed = true;
        Ok(0)
    }
    fn open(&self, h: &Host, tid: u32, path: u64, flags: u64) -> Result<u64> {
        let mut s = self.0.lock().unwrap();
        let services = s.services.ok_or("dlopen runtime is unavailable")?;
        if !matches!(flags, 1 | 2) {
            return Err("dlopen flags are unsupported".into());
        }
        if path == 0 {
            return s.handle(h, Scope::Global);
        }
        let path = String::from_utf8(h.string(path, 256).ok_or("dlopen filename is invalid")?)
            .map_err(|_| "invalid filename")?;
        let name = path.rsplit('/').next().unwrap_or_default();
        if !safe(name)
            || path.contains(['\\', ':'])
            || path.split('/').any(|p| matches!(p, "." | ".."))
        {
            return Err("dlopen filename path is invalid".into());
        }
        let mut graph = services.graph().write().unwrap();
        if let Some(m) = graph.find(name) {
            if !s.visible(m, tid) {
                return Err(
                    "dlopen guest module failed or is initializing on another thread".into(),
                );
            }
            return s.handle(h, Scope::Guest(m.base));
        }
        if name == path && graph.allowed.contains(name) {
            return s.handle(h, Scope::System(path));
        }
        if !s.allowed.contains(name) {
            return Err("dlopen guest module is not configured".into());
        }
        let start = graph.order.len();
        let module = graph.sibling(name, &mut |n| services.resolve(n))?;
        let added = graph.order[start..].to_vec();
        let bases = added.iter().map(|m| m.base).collect::<Vec<_>>();
        if added.is_empty() {
            return s.handle(h, Scope::Guest(module.base));
        }
        if let Err(e) = s.stage(h, &added) {
            graph.finish(&bases, false)?;
            return Err(e);
        }
        graph.finish(&bases, true)?;
        drop(graph);
        if !services.sync() {
            s.failed.extend(bases);
            return Err("native metadata unavailable".into());
        }
        for &a in &bases {
            s.owners.insert(a, tid);
        }
        for (i, m) in added.iter().enumerate() {
            drop(s);
            let result = m
                .init
                .iter()
                .try_for_each(|&pc| services.invoke(pc, [0; 8]).map(|_| ()));
            s = self.0.lock().unwrap();
            s.owners.remove(&m.base);
            if let Err(e) = result {
                for &a in &bases[i..] {
                    s.failed.insert(a);
                    s.owners.remove(&a);
                }
                return Err(format!("dlopen guest module initializer failed: {e}"));
            }
        }
        s.handle(h, Scope::Guest(module.base))
    }
    fn iterate(&self, h: &Host, tid: u32, pc: u64, data: u64) -> Result<u64> {
        if pc == 0 {
            return Err("dl_iterate_phdr callback is null".into());
        }
        let mut s = self.0.lock().unwrap();
        let services = s.services.ok_or("dl_iterate_phdr runtime unavailable")?;
        let records = s
            .records
            .iter()
            .filter(|m| s.visible(&m.image, tid))
            .cloned()
            .collect::<Vec<_>>();
        let adds = s.records.len() as u64;
        let p = h.allocate(64, true).ok_or("cannot allocate dl_phdr_info")?;
        s.iterations += 1;
        drop(s);
        let result = (|| {
            for r in records {
                let mut info = [0; 64];
                for (slot, value) in info.chunks_exact_mut(8).zip([
                    r.image.bias,
                    r.name,
                    r.headers,
                    (r.image.headers.len() / 56) as u64,
                    adds,
                ]) {
                    slot.copy_from_slice(&value.to_le_bytes());
                }
                if !h.write(p, &info) {
                    return Err("dl_iterate_phdr info write failed".into());
                }
                let value = services.invoke(pc, [p, 64, data, 0, 0, 0, 0, 0])? as i32;
                if value != 0 {
                    return Ok(value as i64 as u64);
                }
            }
            Ok(0)
        })();
        self.0.lock().unwrap().iterations -= 1;
        if !h.release(p) {
            return Err("dl_iterate_phdr release failed".into());
        }
        result
    }
}
pub fn dispatch(c: &mut Call, name: &str) -> Outcome {
    let (h, loader, a, b) = (c.host, &c.runtime.dl, c.x(0), c.x(1));
    let tid = h
        .thread_id()
        .ok_or("dynamic loader caller is not attached")?;
    let value = match name {
        "dlopen" => loader.open(h, tid, a, b),
        "dlclose" => loader.0.lock().unwrap().close(h, a),
        "dlsym" => match h.string(b, 256).filter(|n| !n.is_empty()) {
            Some(symbol) => loader.0.lock().unwrap().lookup(tid, a, &symbol),
            None => Err("dlsym symbol name is invalid".into()),
        },
        "dlerror" => Ok(loader
            .0
            .lock()
            .unwrap()
            .errors
            .get_mut(&tid)
            .map_or(
                0,
                |(p, pending)| if std::mem::take(pending) { *p } else { 0 },
            )),
        "dladdr" => return c.ret(loader.0.lock().unwrap().address(h, tid, a, b)?),
        "dl_iterate_phdr" => return c.ret(loader.iterate(h, tid, a, b)?),
        _ => return Err("unknown dynamic loader import".into()),
    };
    match value {
        Ok(v) => c.ret(v),
        Err(e) => {
            loader.0.lock().unwrap().error(h, tid, &e)?;
            c.ret(if name == "dlclose" { u64::MAX } else { 0 })
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::Guest;
    #[test]
    fn handles_keep_scope_and_errors_are_consumed_once() {
        let g = Guest::new();
        let h = &g.runtime.host;
        let mut state = State::default();
        let first = state.handle(h, Scope::Global).unwrap();
        assert_eq!(first, state.handle(h, Scope::Global).unwrap());
        let second = state.handle(h, Scope::System("libm.so".into())).unwrap();
        assert_ne!(first, second);
        state.close(h, first).unwrap();
        assert_eq!(state.handles.len(), 2);
        state.close(h, first).unwrap();
        assert!(state.close(h, first).is_err());
        state.close(h, second).unwrap();
        assert_eq!(g.live_allocations(), 0);
        assert_eq!(g.call("dlclose", &[0]), u64::MAX);
        let p = g.call("dlerror", &[]);
        assert_ne!(p, 0);
        assert_eq!(h.string(p, 256).unwrap(), b"dlclose handle is not owned");
        assert_eq!(g.call("dlerror", &[]), 0);
        g.runtime.dl.control(h, 2).unwrap();
        assert_eq!(g.live_allocations(), 0);
    }
}
