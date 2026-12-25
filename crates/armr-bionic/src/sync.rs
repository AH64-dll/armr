//! Process-local synchronization for guest calls. All object addresses are
//! checked and keyed by the actual guest allocation identity. Registering
//! condition waiters and releasing the associated mutex is indivisible
//! under this registry lock. No guest memory lock is held while waiting.
use crate::{DispatchError, Errno, GuestMemory, Return};
use armr_memory::broker::GuestMemoryBroker;
use armr_platform::{Clock, ClockSource};
use std::{
    collections::BTreeMap,
    sync::{Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};
const LIMIT: usize = 4096;
const DESTROYED: u32 = 0xdeadc04d;
const MUTEX_ATTR: u32 = 0x49534d41;
const COND_ATTR: u32 = 0x49534341;
type Key = (u64, u64);
pub(crate) const NAMES: &[&str] = &[
    "pthread_rwlock_init",
    "pthread_rwlock_destroy",
    "pthread_rwlock_rdlock",
    "pthread_rwlock_tryrdlock",
    "pthread_rwlock_wrlock",
    "pthread_rwlock_trywrlock",
    "pthread_rwlock_unlock",
    "sem_init",
    "sem_wait",
    "sem_trywait",
    "sem_timedwait",
    "sem_post",
    "sem_destroy",
    "pthread_mutex_init",
    "pthread_mutex_destroy",
    "pthread_mutex_lock",
    "pthread_mutex_trylock",
    "pthread_mutex_unlock",
    "pthread_mutexattr_init",
    "pthread_mutexattr_destroy",
    "pthread_mutexattr_settype",
    "pthread_mutexattr_setpshared",
    "pthread_cond_init",
    "pthread_cond_destroy",
    "pthread_cond_wait",
    "pthread_cond_timedwait",
    "pthread_cond_signal",
    "pthread_cond_broadcast",
    "pthread_condattr_init",
    "pthread_condattr_destroy",
    "pthread_condattr_setclock",
    "pthread_condattr_setpshared",
];
#[derive(Default)]
struct GuestMutex {
    kind: u32,
    owner: Option<u32>,
    depth: u32,
    waiting: usize,
}
#[derive(Default)]
struct Rwlock {
    readers: BTreeMap<u32, u32>,
    total: u32,
    writer: Option<u32>,
    waiting_readers: usize,
    waiting_writers: usize,
}
#[derive(Default)]
struct Condition {
    clock: u32,
    next: u64,
    waiters: BTreeMap<u64, bool>,
}
struct Semaphore {
    value: u32,
    waiting: usize,
}
#[derive(Default)]
struct State {
    stopped: bool,
    mutexes: BTreeMap<Key, GuestMutex>,
    rwlocks: BTreeMap<Key, Rwlock>,
    conditions: BTreeMap<Key, Condition>,
    sems: BTreeMap<Key, Semaphore>,
    mutexattrs: BTreeMap<Key, u32>,
    condattrs: BTreeMap<Key, u32>,
}
#[derive(Default)]
pub struct SyncObjects {
    state: Mutex<State>,
    changed: Condvar,
}
fn key(map: &impl GuestMemoryBroker, addr: u64) -> Result<(Key, u32), Errno> {
    if addr == 0 || addr & 3 != 0 {
        return Err(Errno::INVAL);
    }
    map.with_read(|m| {
        let mut b = [0; 4];
        GuestMemory::read(m, addr, &mut b)?;
        GuestMemory::check_write(m, addr, 4)?;
        let id = m.allocation_id(addr, 4).map_err(|_| Errno::FAULT)?;
        Ok(((addr, id), u32::from_le_bytes(b)))
    })
    .map_err(|_| Errno::IO)?
}
fn write(map: &impl GuestMemoryBroker, k: Key, value: u32) -> Result<(), Errno> {
    map.with_write(|m| {
        if m.allocation_id(k.0, 4).ok() != Some(k.1) {
            return Err(Errno::FAULT);
        }
        GuestMemory::write(m, k.0, &value.to_le_bytes())
    })
    .map_err(|_| Errno::IO)?
}
fn deadline(
    map: &impl GuestMemoryBroker,
    ptr: u64,
    clocks: &impl ClockSource,
    clock: Clock,
) -> Result<Instant, Errno> {
    let mut b = [0; 16];
    map.with_read(|m| GuestMemory::read(m, ptr, &mut b))
        .map_err(|_| Errno::IO)??;
    let sec = i64::from_le_bytes(b[..8].try_into().unwrap());
    let ns = i64::from_le_bytes(b[8..].try_into().unwrap());
    if !(0..1_000_000_000).contains(&ns) {
        return Err(Errno::INVAL);
    }
    let t = clocks.now(clock).map_err(crate::fd::map_io)?;
    let delta = (i128::from(sec) - i128::from(t.seconds)) * 1_000_000_000 + i128::from(ns)
        - i128::from(t.nanoseconds);
    let ns = u64::try_from(delta.max(0)).map_err(|_| Errno::OVERFLOW)?;
    Instant::now()
        .checked_add(Duration::from_nanos(ns))
        .ok_or(Errno::OVERFLOW)
}
impl State {
    fn available(&self, k: Key) -> Result<(), Errno> {
        if self.rwlocks.contains_key(&k)
            || self.mutexes.contains_key(&k)
            || self.conditions.contains_key(&k)
            || self.sems.contains_key(&k)
            || self.mutexattrs.contains_key(&k)
            || self.condattrs.contains_key(&k)
        {
            return Err(Errno::BUSY);
        }
        if self.rwlocks.len()
            + self.mutexes.len()
            + self.conditions.len()
            + self.sems.len()
            + self.mutexattrs.len()
            + self.condattrs.len()
            >= LIMIT
        {
            return Err(Errno::AGAIN);
        }
        Ok(())
    }
    /// `*_init` overwrites whatever the memory held before, as bionic does:
    /// guests reuse memory without calling `*_destroy`. An object which is
    /// held or waited on stays, because other guest threads still depend on it.
    fn prepare_init(&mut self, k: Key) -> Result<(), Errno> {
        let busy = self
            .mutexes
            .get(&k)
            .is_some_and(|m| m.owner.is_some() || m.waiting != 0)
            || self.rwlocks.get(&k).is_some_and(|r| {
                r.writer.is_some()
                    || r.total != 0
                    || r.waiting_readers != 0
                    || r.waiting_writers != 0
            })
            || self
                .conditions
                .get(&k)
                .is_some_and(|c| !c.waiters.is_empty())
            || self.sems.get(&k).is_some_and(|s| s.waiting != 0);
        if busy {
            return Err(Errno::BUSY);
        }
        self.mutexes.remove(&k);
        self.rwlocks.remove(&k);
        self.conditions.remove(&k);
        self.sems.remove(&k);
        self.mutexattrs.remove(&k);
        self.condattrs.remove(&k);
        self.available(k)
    }
    fn ensure_mutex(&mut self, k: Key, marker: u32) -> Result<(), Errno> {
        if self.mutexes.contains_key(&k) {
            return Ok(());
        }
        self.available(k)?;
        // LP64 bionic static initializers: the type sits in bits 14-15.
        let kind = match marker {
            0 => 0,
            0x4000 => 1, // PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP
            0x8000 => 2, // PTHREAD_ERRORCHECK_MUTEX_INITIALIZER_NP
            _ => return Err(Errno::INVAL),
        };
        self.mutexes.insert(
            k,
            GuestMutex {
                kind,
                ..Default::default()
            },
        );
        Ok(())
    }
    fn ensure_rw(&mut self, k: Key, marker: u32) -> Result<(), Errno> {
        if self.rwlocks.contains_key(&k) {
            return Ok(());
        }
        self.available(k)?;
        if marker != 0 {
            return Err(Errno::INVAL);
        }
        self.rwlocks.insert(k, Rwlock::default());
        Ok(())
    }
    fn ensure_cond(&mut self, k: Key, marker: u32) -> Result<(), Errno> {
        if self.conditions.contains_key(&k) {
            return Ok(());
        }
        self.available(k)?;
        if marker != 0 {
            return Err(Errno::INVAL);
        }
        self.conditions.insert(k, Condition::default());
        Ok(())
    }
}
impl SyncObjects {
    pub fn stop(&self) {
        let mut s = self.state.lock().unwrap_or_else(|p| p.into_inner());
        s.stopped = true;
        self.changed.notify_all();
    }
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn wait<'a>(&self, s: MutexGuard<'a, State>, end: Option<Instant>) -> MutexGuard<'a, State> {
        if let Some(at) = end {
            self.changed
                .wait_timeout(
                    s,
                    at.saturating_duration_since(Instant::now())
                        .min(Duration::from_secs(86400)),
                )
                .unwrap_or_else(|p| p.into_inner())
                .0
        } else {
            self.changed.wait(s).unwrap_or_else(|p| p.into_inner())
        }
    }
    fn lock_mutex<'a>(
        &self,
        mut s: MutexGuard<'a, State>,
        k: Key,
        tid: u32,
        try_only: bool,
        map: &impl GuestMemoryBroker,
    ) -> Result<MutexGuard<'a, State>, Errno> {
        let m = s.mutexes.get_mut(&k).ok_or(Errno::INVAL)?;
        if m.owner == Some(tid) {
            if m.kind == 1 {
                m.depth = m.depth.checked_add(1).ok_or(Errno::AGAIN)?;
                return Ok(s);
            }
            return Err(if try_only { Errno::BUSY } else { Errno(35) });
        }
        if try_only && m.owner.is_some() {
            return Err(Errno::BUSY);
        }
        m.waiting += 1;
        while !s.stopped && s.mutexes[&k].owner.is_some() {
            s = self.wait(s, None);
        }
        let stopped = s.stopped;
        let m = s.mutexes.get_mut(&k).ok_or(Errno::INVAL)?;
        m.waiting -= 1;
        if stopped {
            return Err(Errno::INTR);
        }
        write(map, k, 1)?;
        m.owner = Some(tid);
        m.depth = 1;
        Ok(s)
    }
    pub(crate) fn dispatch(
        &self,
        tid: u32,
        name: &str,
        a: [u64; 6],
        map: &impl GuestMemoryBroker,
        clocks: &impl ClockSource,
    ) -> Result<Return, DispatchError> {
        let result = self.run(tid, name, a, map, clocks).map(|()| 0);
        Ok(if name.starts_with("sem_") {
            Return::from_libc(result)
        } else {
            Return::from_pthread(result)
        })
    }
    fn run(
        &self,
        tid: u32,
        name: &str,
        a: [u64; 6],
        map: &impl GuestMemoryBroker,
        clocks: &impl ClockSource,
    ) -> Result<(), Errno> {
        let mut s = self.lock();
        let (k, marker) = key(map, a[0])?;
        if s.stopped {
            return Err(Errno::INTR);
        }
        match name {
            "pthread_rwlock_init" => {
                s.prepare_init(k)?;
                if a[1] != 0 {
                    return Err(Errno::NOTSUP);
                }
                write(map, k, 0)?;
                s.rwlocks.insert(k, Rwlock::default());
                Ok(())
            }
            "pthread_rwlock_destroy" => {
                s.ensure_rw(k, marker)?;
                let r = &s.rwlocks[&k];
                if r.writer.is_some()
                    || r.total != 0
                    || r.waiting_readers != 0
                    || r.waiting_writers != 0
                {
                    return Err(Errno::BUSY);
                }
                write(map, k, DESTROYED)?;
                s.rwlocks.remove(&k);
                Ok(())
            }
            "pthread_rwlock_rdlock"
            | "pthread_rwlock_tryrdlock"
            | "pthread_rwlock_wrlock"
            | "pthread_rwlock_trywrlock" => {
                s.ensure_rw(k, marker)?;
                let writer = matches!(name, "pthread_rwlock_wrlock" | "pthread_rwlock_trywrlock");
                let try_only = matches!(
                    name,
                    "pthread_rwlock_tryrdlock" | "pthread_rwlock_trywrlock"
                );
                let available = |r: &Rwlock| {
                    r.writer.is_none()
                        && if writer {
                            r.total == 0
                        } else {
                            r.waiting_writers == 0 || r.readers.contains_key(&tid)
                        }
                };
                let r = s.rwlocks.get_mut(&k).unwrap();
                if r.writer == Some(tid) || writer && r.readers.contains_key(&tid) {
                    return Err(if try_only { Errno::BUSY } else { Errno(35) });
                }
                if try_only && !available(r) {
                    return Err(Errno::BUSY);
                }
                if !available(r) {
                    if writer {
                        r.waiting_writers += 1;
                    } else {
                        r.waiting_readers += 1;
                    }
                    while !s.stopped && !available(&s.rwlocks[&k]) {
                        s = self.wait(s, None);
                    }
                    let stopped = s.stopped;
                    let r = s.rwlocks.get_mut(&k).unwrap();
                    if writer {
                        r.waiting_writers -= 1;
                        self.changed.notify_all();
                    } else {
                        r.waiting_readers -= 1;
                    }
                    if stopped {
                        self.changed.notify_all();
                        return Err(Errno::INTR);
                    }
                }
                let r = s.rwlocks.get_mut(&k).unwrap();
                if writer {
                    write(map, k, 1)?;
                    r.writer = Some(tid);
                } else {
                    let depth = r
                        .readers
                        .get(&tid)
                        .copied()
                        .unwrap_or(0)
                        .checked_add(1)
                        .ok_or(Errno::AGAIN)?;
                    let total = r.total.checked_add(1).ok_or(Errno::AGAIN)?;
                    write(map, k, 1)?;
                    r.readers.insert(tid, depth);
                    r.total = total;
                }
                Ok(())
            }
            "pthread_rwlock_unlock" => {
                s.ensure_rw(k, marker)?;
                let r = s.rwlocks.get_mut(&k).unwrap();
                if let Some(w) = r.writer {
                    if w != tid {
                        return Err(Errno(1));
                    }
                    write(map, k, 0)?;
                    r.writer = None;
                } else {
                    let depth = r.readers.get(&tid).copied().ok_or(Errno(1))?;
                    write(map, k, u32::from(r.total > 1))?;
                    r.total -= 1;
                    if depth == 1 {
                        r.readers.remove(&tid);
                    } else {
                        r.readers.insert(tid, depth - 1);
                    }
                }
                self.changed.notify_all();
                Ok(())
            }
            "sem_init" => {
                s.prepare_init(k)?;
                if a[1] as i32 != 0 {
                    return Err(Errno::NOTSUP);
                }
                let val = a[2] as u32;
                if val > i32::MAX as u32 {
                    return Err(Errno::INVAL);
                }
                write(map, k, val)?;
                s.sems.insert(
                    k,
                    Semaphore {
                        value: val,
                        waiting: 0,
                    },
                );
                Ok(())
            }
            "sem_destroy" => {
                let sem = s.sems.get(&k).ok_or(Errno::INVAL)?;
                if sem.waiting != 0 {
                    return Err(Errno::BUSY);
                }
                write(map, k, DESTROYED)?;
                s.sems.remove(&k);
                Ok(())
            }
            "sem_post" => {
                let sem = s.sems.get_mut(&k).ok_or(Errno::INVAL)?;
                if sem.value >= i32::MAX as u32 {
                    return Err(Errno::OVERFLOW);
                }
                write(map, k, sem.value + 1)?;
                sem.value += 1;
                self.changed.notify_all();
                Ok(())
            }
            "sem_wait" | "sem_trywait" | "sem_timedwait" => {
                let end = if name == "sem_timedwait" {
                    Some(deadline(map, a[1], clocks, Clock::Realtime)?)
                } else {
                    None
                };
                let sem = s.sems.get_mut(&k).ok_or(Errno::INVAL)?;
                if name == "sem_trywait" && sem.value == 0 {
                    return Err(Errno::AGAIN);
                }
                sem.waiting += 1;
                while !s.stopped && s.sems[&k].value == 0 && end.is_none_or(|e| e > Instant::now())
                {
                    s = self.wait(s, end);
                }
                let stopped = s.stopped;
                let sem = s.sems.get_mut(&k).ok_or(Errno::INVAL)?;
                sem.waiting -= 1;
                if stopped {
                    return Err(Errno::INTR);
                }
                if sem.value == 0 {
                    return Err(Errno(110));
                }
                write(map, k, sem.value - 1)?;
                sem.value -= 1;
                Ok(())
            }
            "pthread_mutexattr_init" => {
                s.prepare_init(k)?;
                write(map, k, MUTEX_ATTR)?;
                s.mutexattrs.insert(k, 0);
                Ok(())
            }
            "pthread_mutexattr_destroy" => {
                if !s.mutexattrs.contains_key(&k) {
                    return Err(Errno::INVAL);
                }
                write(map, k, DESTROYED)?;
                s.mutexattrs.remove(&k);
                Ok(())
            }
            "pthread_mutexattr_settype" => {
                let v = s.mutexattrs.get_mut(&k).ok_or(Errno::INVAL)?;
                if a[1] as u32 > 2 {
                    return Err(Errno::INVAL);
                }
                *v = a[1] as u32;
                Ok(())
            }
            "pthread_mutexattr_setpshared" => {
                if !s.mutexattrs.contains_key(&k) {
                    return Err(Errno::INVAL);
                }
                if a[1] as i32 != 0 {
                    return Err(Errno::NOTSUP);
                }
                Ok(())
            }
            "pthread_mutex_init" => {
                s.prepare_init(k)?;
                let kind = if a[1] == 0 {
                    0
                } else {
                    let attr = key(map, a[1])?.0;
                    *s.mutexattrs.get(&attr).ok_or(Errno::INVAL)?
                };
                write(map, k, 0)?;
                s.mutexes.insert(
                    k,
                    GuestMutex {
                        kind,
                        ..Default::default()
                    },
                );
                Ok(())
            }
            "pthread_mutex_destroy" => {
                s.ensure_mutex(k, marker)?;
                let m = &s.mutexes[&k];
                if m.owner.is_some() || m.waiting != 0 {
                    return Err(Errno::BUSY);
                }
                write(map, k, DESTROYED)?;
                s.mutexes.remove(&k);
                Ok(())
            }
            "pthread_mutex_lock" | "pthread_mutex_trylock" => {
                s.ensure_mutex(k, marker)?;
                drop(self.lock_mutex(s, k, tid, name == "pthread_mutex_trylock", map)?);
                Ok(())
            }
            "pthread_mutex_unlock" => {
                s.ensure_mutex(k, marker)?;
                let m = s.mutexes.get_mut(&k).unwrap();
                if m.owner != Some(tid) {
                    return Err(Errno(1));
                }
                if m.depth > 1 {
                    m.depth -= 1;
                    return Ok(());
                }
                write(map, k, 0)?;
                m.owner = None;
                m.depth = 0;
                self.changed.notify_all();
                Ok(())
            }
            "pthread_condattr_init" => {
                s.prepare_init(k)?;
                write(map, k, COND_ATTR)?;
                s.condattrs.insert(k, 0);
                Ok(())
            }
            "pthread_condattr_destroy" => {
                if !s.condattrs.contains_key(&k) {
                    return Err(Errno::INVAL);
                }
                write(map, k, DESTROYED)?;
                s.condattrs.remove(&k);
                Ok(())
            }
            "pthread_condattr_setclock" => {
                let v = s.condattrs.get_mut(&k).ok_or(Errno::INVAL)?;
                if a[1] as u32 > 1 {
                    return Err(Errno::INVAL);
                }
                *v = a[1] as u32;
                Ok(())
            }
            "pthread_condattr_setpshared" => {
                if !s.condattrs.contains_key(&k) {
                    return Err(Errno::INVAL);
                }
                if a[1] as i32 != 0 {
                    return Err(Errno::NOTSUP);
                }
                Ok(())
            }
            "pthread_cond_init" => {
                s.prepare_init(k)?;
                let clock = if a[1] == 0 {
                    0
                } else {
                    let attr = key(map, a[1])?.0;
                    *s.condattrs.get(&attr).ok_or(Errno::INVAL)?
                };
                write(map, k, 0)?;
                s.conditions.insert(
                    k,
                    Condition {
                        clock,
                        ..Default::default()
                    },
                );
                Ok(())
            }
            "pthread_cond_destroy" => {
                s.ensure_cond(k, marker)?;
                if !s.conditions[&k].waiters.is_empty() {
                    return Err(Errno::BUSY);
                }
                write(map, k, DESTROYED)?;
                s.conditions.remove(&k);
                Ok(())
            }
            "pthread_cond_signal" | "pthread_cond_broadcast" => {
                s.ensure_cond(k, marker)?;
                for v in s.conditions.get_mut(&k).unwrap().waiters.values_mut() {
                    if !*v {
                        *v = true;
                        if name == "pthread_cond_signal" {
                            break;
                        }
                    }
                }
                self.changed.notify_all();
                Ok(())
            }
            "pthread_cond_wait" | "pthread_cond_timedwait" => {
                s.ensure_cond(k, marker)?;
                let mk = key(map, a[1])?.0;
                let m = s.mutexes.get(&mk).ok_or(Errno::INVAL)?;
                if m.owner != Some(tid) || m.depth != 1 {
                    return Err(Errno(1));
                }
                let c = &s.conditions[&k];
                if c.waiters.len() >= LIMIT {
                    return Err(Errno::AGAIN);
                }
                let end = if name == "pthread_cond_timedwait" {
                    Some(deadline(
                        map,
                        a[2],
                        clocks,
                        if c.clock == 0 {
                            Clock::Realtime
                        } else {
                            Clock::Monotonic
                        },
                    )?)
                } else {
                    None
                };
                let ticket = c.next.checked_add(1).ok_or(Errno::OVERFLOW)?;
                write(map, mk, 0)?;
                let m = s.mutexes.get_mut(&mk).unwrap();
                m.owner = None;
                m.depth = 0;
                // Prevent mutex destruction while an actual cond waiter may need it back.
                m.waiting += 1;
                let c = s.conditions.get_mut(&k).unwrap();
                c.next = ticket;
                c.waiters.insert(ticket, false);
                self.changed.notify_all();
                while !s.stopped
                    && !s.conditions[&k].waiters[&ticket]
                    && end.is_none_or(|e| e > Instant::now())
                {
                    s = self.wait(s, end);
                }
                let stopped = s.stopped;
                let c = s.conditions.get_mut(&k).unwrap();
                let signaled = c.waiters.remove(&ticket).unwrap();
                s.mutexes.get_mut(&mk).unwrap().waiting -= 1;
                if stopped {
                    return Err(Errno::INTR);
                }
                // Normal wake and valid timeout reacquire the mutex before returning.
                drop(self.lock_mutex(s, mk, tid, false, map)?);
                if signaled {
                    Ok(())
                } else {
                    Err(Errno(110))
                }
            }
            _ => Err(Errno::NOTSUP),
        }
    }
}
