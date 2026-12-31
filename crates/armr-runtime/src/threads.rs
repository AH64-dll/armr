//! Attached native threads and guest TPIDR_EL0 storage.
use crate::{abi::thread_platform as os, call::Stop, signals, Call, Host, Outcome};
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard},
};
struct Thread {
    storage: u64,
    id: u32,
    nice: i32,
    name: Option<(String, os::Name)>,
}
#[derive(Default)]
struct Table {
    by_native: HashMap<u32, Thread>,
    last: u32,
    guard: u64,
    admission_closed: bool,
}
#[derive(Default)]
pub struct Threads {
    table: Mutex<Table>,
    pub signals: signals::State,
}
impl Threads {
    fn lock(&self) -> MutexGuard<'_, Table> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn attach(&self, h: &Host, supplied: Option<u64>) -> Outcome {
        let key = os::current();
        let mut t = self.lock();
        if t.admission_closed {
            return Err("guest thread admission is closed".into());
        }
        if let Some(current) = t.by_native.get(&key) {
            if supplied.is_some_and(|s| s != current.storage) {
                return Err("current thread already has different guest storage".into());
            }
            return Ok(());
        }
        let id = t.last.checked_add(1).ok_or("guest thread IDs exhausted")?;
        Self::ensure_guard(&mut t)?;
        let mut bytes = [0; 64];
        let storage = if let Some(addr) = supplied {
            let end = addr
                .checked_add(63)
                .ok_or("guest thread storage range overflow")?;
            if t.by_native
                .values()
                .any(|x| x.storage <= end && addr <= x.storage.saturating_add(63))
            {
                return Err("guest thread storage is already attached".into());
            }
            if addr == 0 || !h.read(addr, &mut bytes) {
                return Err("guest thread storage is not a writable allocation".into());
            }
            addr
        } else {
            h.allocate(64, true)
                .ok_or("guest thread storage allocation failed")?
        };
        bytes[..4].fill(0);
        bytes[40..48].copy_from_slice(&t.guard.to_le_bytes());
        if !h.write(storage, &bytes) {
            if supplied.is_none() {
                h.release(storage);
            }
            return Err("guest thread storage initialization failed".into());
        }
        t.last = id;
        t.by_native.insert(
            key,
            Thread {
                storage,
                id,
                nice: 0,
                name: None,
            },
        );
        Ok(())
    }
    pub fn detach(&self, h: &Host, release: bool) -> Result<u64, String> {
        let key = os::current();
        let mut t = self.lock();
        let thread = t
            .by_native
            .get(&key)
            .ok_or("current thread has no guest errno allocation")?;
        if let Some((_, original)) = &thread.name {
            os::rename(original)
                .map_err(|e| format!("native thread description restoration failed: {e}"))?
        }
        let storage = thread.storage;
        if release && !h.release(storage) {
            return Err("guest thread storage release failed".into());
        }
        self.signals
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .detach(thread.id);
        t.by_native.remove(&key);
        Ok(storage)
    }
    pub fn storage(&self) -> Option<u64> {
        self.lock().by_native.get(&os::current()).map(|x| x.storage)
    }
    pub fn id(&self) -> Option<u32> {
        self.lock().by_native.get(&os::current()).map(|x| x.id)
    }
    /// Snapshot attached monotonically allocated guest identities. The input
    /// service uses this to drop unreferenced loopers from exited workers.
    pub(crate) fn active_ids(&self) -> Vec<u32> {
        self.lock()
            .by_native
            .values()
            .map(|thread| thread.id)
            .collect()
    }
    pub(crate) fn attachment_count(&self) -> usize {
        self.lock().by_native.len()
    }
    // A refused orderly close does not mutate admission.
    pub(crate) fn seal_idle(&self) -> Outcome {
        let mut t = self.lock();
        if !t.by_native.is_empty() {
            return Err("bionic runtime still has attached guest threads".into());
        }
        t.admission_closed = true;
        Ok(())
    }
    pub(crate) fn close_admission(&self) {
        self.lock().admission_closed = true;
    }
    pub fn attached(&self, addr: u64) -> bool {
        self.lock().by_native.values().any(|x| x.storage == addr)
    }
    // The process-global Android canary and the TLS canary share one
    // cryptographically initialized value, even before the first attachment.
    fn ensure_guard(t: &mut Table) -> Result<u64, String> {
        if t.guard == 0 {
            for _ in 0..4 {
                let mut bytes = [0; 8];
                getrandom::fill(&mut bytes).map_err(|_| "native stack-guard generation failed")?;
                t.guard = u64::from_le_bytes(bytes) & !255;
                if t.guard != 0 {
                    break;
                }
            }
            if t.guard == 0 {
                return Err("native stack-guard generation returned zero".into());
            }
        }
        Ok(t.guard)
    }
    pub(crate) fn initialize_guard(&self) -> Result<u64, String> {
        Self::ensure_guard(&mut self.lock())
    }
    pub fn guard(&self) -> u64 {
        self.lock().guard
    }
    pub fn name(&self) -> Option<String> {
        self.lock()
            .by_native
            .get(&os::current())?
            .name
            .as_ref()
            .map(|x| x.0.clone())
    }
    pub fn rename(&self, bytes: &[u8], java: bool) -> i32 {
        if bytes.len() > if java { i32::MAX as usize } else { 15 } || bytes.contains(&0) {
            return 22;
        }
        let Ok(name) = std::str::from_utf8(bytes) else {
            return 22;
        };
        let mut t = self.lock();
        let Some(thread) = t.by_native.get_mut(&os::current()) else {
            return 22;
        };
        let original = match &thread.name {
            Some((_, old)) => old.clone(),
            None => match os::name() {
                Ok(s) => s,
                Err(_) => return 5,
            },
        };
        if os::rename(&os::encode(name)).is_err() {
            return 5;
        }
        thread.name = Some((name.to_owned(), original));
        0
    }
    pub fn nice(&self, id: u32, new: Option<i32>) -> Result<i32, String> {
        let mut t = self.lock();
        let (&native, thread) = t
            .by_native
            .iter_mut()
            .find(|(_, v)| v.id == id)
            .ok_or("guest thread priority target is not attached")?;
        if let Some(n) = new {
            if !(-20..=19).contains(&n) {
                return Err("guest thread priority id is invalid".into());
            }
            os::priority(native, n)
                .map_err(|e| format!("native thread priority update failed: {e}"))?;
            thread.nice = n;
        }
        Ok(thread.nice)
    }
    pub fn affinity(&self, id: u32, new: Option<u64>) -> Result<u64, String> {
        if new == Some(0) {
            return Err("guest thread affinity arguments are invalid".into());
        }
        let t = self.lock();
        let (&native, _) = t
            .by_native
            .iter()
            .find(|(_, v)| v.id == id)
            .ok_or("guest thread affinity target is not attached")?;
        os::affinity(native, new)
            .map_err(|e| format!("native thread affinity operation failed: {e}"))
    }
}
pub fn dispatch(c: &mut Call, name: &str) -> Outcome {
    let t = c.host.threads().ok_or("guest thread state unavailable")?;
    match name {
        "__errno" | "pthread_self" => c.ret(
            t.storage()
                .ok_or("current thread is not attached to bionic state")?,
        ),
        "pthread_equal" => c.ret(u64::from(c.x(0) == c.x(1))),
        "gettid" => c.ret(
            t.id()
                .ok_or("current thread has no guest thread id")?
                .into(),
        ),
        "sched_yield" => {
            std::thread::yield_now();
            c.ret(0)
        }
        "pthread_setname_np" => {
            if t.storage() != Some(c.x(0)) {
                return c.ret(3);
            }
            let addr = c.x(1);
            if addr == 0 {
                return c.ret(14);
            }
            let (len, stop) = c.host.string_length(addr, 16);
            match stop {
                Stop::Bound => c.ret(34),
                Stop::Unreadable => c.ret(14),
                Stop::Terminator => match c.host.bytes(addr, len) {
                    Ok(bytes) => c.ret_int(t.rename(&bytes, false)),
                    Err(_) => c.ret(14),
                },
            }
        }
        _ => Err("unknown thread import".into()),
    }
}

#[cfg(all(test, unix))]
#[test]
fn detach_clears_masks_and_preserves_external_storage() {
    let g = crate::testing::Guest::new();
    let h = &g.runtime.host;
    let t = h.threads().unwrap();
    t.attach(h, Some(g.data)).unwrap();
    assert_ne!(t.guard(), 0);
    assert_eq!(g.bytes(g.data + 40, 8), t.guard().to_le_bytes());
    assert_eq!(g.call("__errno", &[]), g.call("pthread_self", &[]));
    assert_eq!(g.call("pthread_kill", &[g.data, 0]), 0);
    assert_eq!(g.call("sigfillset", &[g.data + 64]), 0);
    assert_eq!(g.call("sigprocmask", &[2, g.data + 64, 0]), 0);
    assert_eq!(t.detach(h, false).unwrap(), g.data);
    assert_eq!(g.call("pthread_kill", &[g.data, 0]), 3);
    assert_eq!(g.call("sigprocmask", &[0, 0, g.data + 64]), 0);
    assert_eq!(g.bytes(g.data + 64, 8), [0; 8]);
}
