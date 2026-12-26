//! One synchronization domain per guest. State changes, futex comparisons
//! and waiter publication share a mutex. Condvar::wait releases it atomically.
//! Unrelated queues never need to wake one another.
use crate::{Call, Host, Outcome};
use armr_platform::{Clock, ClockSource, SystemClocks};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, ThreadId},
    time::{Duration, Instant},
};
const INVALID: i32 = 22;
const BUSY: i32 = 16;
const AGAIN: i32 = 11;
const TIMEOUT: i32 = 110;
const DEAD: u32 = 0xdeadc04d;
const MA: u32 = 0x49534d41;
const CA: u32 = 0x49534341;
type Status = Result<u64, i32>;
type Guard<'a> = MutexGuard<'a, State>;
type Deadline = Option<Instant>;
fn deadline(h: &Host, p: u64, clock: Option<Clock>) -> Result<Instant, i32> {
    let mut t = [0; 16];
    if !h.read(p, &mut t) {
        return Err(if clock.is_none() { 14 } else { INVALID });
    }
    let sec = i64::from_le_bytes(t[..8].try_into().unwrap());
    let ns = i64::from_le_bytes(t[8..].try_into().unwrap());
    if sec < 0 || !(0..1_000_000_000).contains(&ns) {
        return Err(INVALID);
    }
    let mut d = Duration::new(sec as u64, ns as u32);
    if let Some(clock) = clock {
        let now = SystemClocks.now(clock).map_err(|_| INVALID)?;
        d = d.saturating_sub(Duration::new(now.seconds as u64, now.nanoseconds));
    }
    Instant::now().checked_add(d).ok_or(INVALID)
}
fn word(h: &Host, a: u64, v: u32) -> Result<(), i32> {
    if a == 0 || a % 4 != 0 || !h.write_u32(a, v) {
        Err(INVALID)
    } else {
        Ok(())
    }
}
#[derive(Default)]
struct Lock {
    owner: Option<ThreadId>,
    depth: usize,
    kind: u64,
    readers: HashMap<ThreadId, usize>,
    waiting: usize,
    available: Arc<Condvar>,
}
#[derive(Default)]
struct Queue {
    clock: u64,
    waiters: VecDeque<Arc<Condvar>>,
}
impl Queue {
    fn wake(&mut self, n: usize) -> usize {
        let count = n.min(self.waiters.len());
        for waiter in self.waiters.drain(..count) {
            waiter.notify_one()
        }
        count
    }
}
#[derive(Default)]
struct Semaphore {
    value: u32,
    waiting: usize,
    available: Arc<Condvar>,
}
#[derive(Default)]
struct State {
    exiting: bool,
    locks: HashMap<(bool, u64), Lock>,
    attrs: HashMap<(bool, u64), u64>,
    queues: HashMap<(bool, u64), Queue>,
    sems: HashMap<u64, Semaphore>,
}
#[derive(Default)]
pub struct Domain(Mutex<State>);
impl State {
    fn mutex(&mut self, h: &Host, a: u64, rw: bool) -> Result<&mut Lock, i32> {
        if a % 4 != 0 || a == 0 {
            return Err(INVALID);
        }
        let slot = self.locks.entry((rw, a));
        if let std::collections::hash_map::Entry::Vacant(v) = slot {
            let kind = match h.read_u32(a).ok_or(INVALID)? {
                0 => 0,
                0x4000 if !rw => 1,
                0x8000 if !rw => 2,
                _ => return Err(INVALID),
            };
            Ok(v.insert(Lock {
                kind,
                ..Lock::default()
            }))
        } else {
            Ok(slot.or_default())
        }
    }
    fn unlock(&mut self, h: &Host, a: u64, rw: bool, wait: bool) -> Status {
        let m = self.mutex(h, a, rw)?;
        let me = thread::current().id();
        if let Some(n) = m.readers.get_mut(&me) {
            if *n == 1 {
                m.readers.remove(&me);
            } else {
                *n -= 1
            }
        } else {
            if m.owner != Some(me) {
                return Err(1);
            }
            if m.depth > 1 {
                if wait {
                    return Err(INVALID);
                }
                m.depth -= 1;
                return Ok(0);
            }
            word(h, a, 0)?;
            m.depth = 0;
            m.owner = None;
        }
        if m.readers.is_empty() {
            m.available.notify_all()
        }
        Ok(0)
    }
    fn queue(&mut self, h: &Host, a: u64) -> Result<&mut Queue, i32> {
        if a == 0 || a % 4 != 0 {
            return Err(INVALID);
        }
        if !self.queues.contains_key(&(false, a)) && h.read_u32(a) != Some(0) {
            return Err(INVALID);
        }
        Ok(self.queues.entry((false, a)).or_default())
    }
}
impl Domain {
    fn lock<'a>(
        &'a self,
        mut s: Guard<'a>,
        h: &Host,
        a: u64,
        rw: bool,
        reader: bool,
        try_only: bool,
    ) -> Status {
        let me = thread::current().id();
        loop {
            let m = s.mutex(h, a, rw)?;
            if m.owner.is_none() && (reader || m.readers.is_empty()) {
                if reader {
                    *m.readers.entry(me).or_default() += 1;
                } else {
                    word(h, a, 1)?;
                    m.owner = Some(me);
                    m.depth = 1;
                }
                return Ok(0);
            }
            if m.owner == Some(me) && m.kind == 1 && !rw {
                m.depth = m.depth.checked_add(1).ok_or(AGAIN)?;
                return Ok(0);
            }
            if try_only {
                return Err(BUSY);
            }
            if m.owner == Some(me) || m.readers.contains_key(&me) {
                return Err(35);
            }
            if s.exiting {
                return Err(4);
            }
            let m = s.locks.get_mut(&(rw, a)).unwrap();
            m.waiting += 1;
            let cv = m.available.clone();
            s = cv.wait(s).unwrap();
            s.locks.get_mut(&(rw, a)).unwrap().waiting -= 1;
        }
    }
    fn wait<'a>(
        &'a self,
        mut s: Guard<'a>,
        h: &Host,
        key: (bool, u64),
        mutex: u64,
        until: Deadline,
    ) -> Status {
        if s.exiting {
            return Err(4);
        }
        let waiter = Arc::new(Condvar::new());
        let queue = s.queues.entry(key).or_default();
        queue.waiters.push_back(waiter.clone());
        if !key.0 {
            if let Err(e) = s.unlock(h, mutex, false, true) {
                s.queues.get_mut(&key).unwrap().waiters.pop_back();
                return Err(e);
            }
            // Pin the guest mutex until the waiter reacquires it.
            s.locks.get_mut(&(false, mutex)).unwrap().waiting += 1;
        }
        let result = loop {
            let Some(pos) = s
                .queues
                .get(&key)
                .and_then(|q| q.waiters.iter().position(|w| Arc::ptr_eq(w, &waiter)))
            else {
                break Ok(0);
            };
            if let Some(end) = until {
                let Some(remaining) = end.checked_duration_since(Instant::now()) else {
                    s.queues.get_mut(&key).unwrap().waiters.remove(pos);
                    break Err(TIMEOUT);
                };
                s = waiter.wait_timeout(s, remaining).unwrap().0;
            } else {
                s = waiter.wait(s).unwrap()
            }
        };
        if key.0 {
            if s.queues.get(&key).is_some_and(|q| q.waiters.is_empty()) {
                s.queues.remove(&key);
            }
        } else {
            s.locks.get_mut(&(false, mutex)).unwrap().waiting -= 1;
            self.lock(s, h, mutex, false, false, false)?;
        }
        result
    }
    pub fn futex(&self, h: &Host, a: u64, wake: bool, value: u32, timeout: u64) -> Status {
        if a % 4 != 0 {
            return Err(INVALID);
        }
        let until = if !wake && timeout != 0 {
            Some(deadline(h, timeout, None)?)
        } else {
            None
        };
        let mut s = self.0.lock().unwrap();
        let observed = h.read_u32(a).ok_or(14)?;
        if wake {
            return Ok(s
                .queues
                .get_mut(&(true, a))
                .map_or(0, |q| q.wake(value as usize)) as u64);
        }
        if observed != value {
            return Err(AGAIN);
        }
        self.wait(s, h, (true, a), 0, until)
    }
    fn sem(&self, h: &Host, name: &str, a: u64, b: u64, c: u64) -> Status {
        let mut s = self.0.lock().unwrap();
        if name == "sem_init" {
            if b != 0 || c > i32::MAX as u64 {
                return Err(INVALID);
            }
            if s.sems.contains_key(&a) {
                return Err(BUSY);
            }
            word(h, a, c as u32)?;
            s.sems.insert(
                a,
                Semaphore {
                    value: c as u32,
                    ..Semaphore::default()
                },
            );
            return Ok(0);
        }
        let mut until = None;
        loop {
            let exiting = s.exiting;
            let sem = s.sems.get_mut(&a).ok_or(INVALID)?;
            match name {
                "sem_destroy" => {
                    if sem.waiting != 0 {
                        return Err(BUSY);
                    }
                    word(h, a, DEAD)?;
                    s.sems.remove(&a);
                    return Ok(0);
                }
                "sem_post" => {
                    if sem.value == i32::MAX as u32 {
                        return Err(75);
                    }
                    word(h, a, sem.value + 1)?;
                    sem.value += 1;
                    sem.available.notify_one();
                    return Ok(0);
                }
                _ if sem.value > 0 => {
                    word(h, a, sem.value - 1)?;
                    sem.value -= 1;
                    return Ok(0);
                }
                "sem_trywait" => return Err(AGAIN),
                "sem_timedwait" if until.is_none() => {
                    until = Some(deadline(h, b, Some(Clock::Realtime))?)
                }
                _ => {}
            }
            if exiting {
                return Err(4);
            }
            let cv = sem.available.clone();
            if let Some(end) = until {
                let d = end.checked_duration_since(Instant::now()).ok_or(TIMEOUT)?;
                sem.waiting += 1;
                s = cv.wait_timeout(s, d).unwrap().0;
            } else {
                sem.waiting += 1;
                s = cv.wait(s).unwrap()
            }
            s.sems.get_mut(&a).unwrap().waiting -= 1;
        }
    }
    pub fn call(&self, h: &Host, name: &str, a: u64, b: u64, c: u64) -> Status {
        // Preserve the host's null-page compatibility for uninitialized
        // device singletons. Never override a mapped or destroyed object.
        if a < 0x10000
            && matches!(
                name,
                "pthread_mutex_lock"
                    | "pthread_mutex_trylock"
                    | "pthread_mutex_unlock"
                    | "pthread_cond_signal"
                    | "pthread_cond_broadcast"
            )
            && h.read_u32(a).is_none()
        {
            if name == "pthread_mutex_lock" {
                static COUNT: std::sync::atomic::AtomicUsize =
                    std::sync::atomic::AtomicUsize::new(0);
                if COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 12 {
                    crate::log(&format!("ISOMR_MUTEX_PHANTOM lock address=0x{a:x}"));
                }
            }
            return Ok(0);
        }
        if name.starts_with("sem_") {
            return self.sem(h, name, a, b, c);
        }
        let mut s = self.0.lock().unwrap();
        let rw = name.starts_with("pthread_rwlock");
        let cond = name.starts_with("pthread_cond");
        let key = (false, a);
        let attr = (cond, a);
        match name {
            "pthread_mutexattr_init" | "pthread_condattr_init" => {
                if s.attrs.contains_key(&attr) {
                    return Err(BUSY);
                }
                word(h, a, if cond { CA } else { MA })?;
                s.attrs.insert(attr, 0);
            }
            "pthread_mutexattr_destroy" | "pthread_condattr_destroy" => {
                if !s.attrs.contains_key(&attr) {
                    return Err(INVALID);
                }
                word(h, a, DEAD)?;
                s.attrs.remove(&attr);
            }
            "pthread_mutexattr_settype" | "pthread_condattr_setclock" => {
                if b > if cond { 1 } else { 2 } {
                    return Err(INVALID);
                }
                *s.attrs.get_mut(&attr).ok_or(INVALID)? = b;
            }
            "pthread_mutexattr_setpshared" => {
                if b > 1 || !s.attrs.contains_key(&attr) {
                    return Err(INVALID);
                }
            }
            "pthread_mutex_init" | "pthread_rwlock_init" | "pthread_cond_init" => {
                let kind = if b == 0 {
                    0
                } else if rw {
                    return Err(INVALID);
                } else {
                    *s.attrs.get(&(cond, b)).ok_or(INVALID)?
                };
                if cond {
                    if s.queues.contains_key(&key) {
                        return Err(BUSY);
                    }
                    word(h, a, 0)?;
                    s.queues.insert(
                        key,
                        Queue {
                            clock: kind,
                            ..Queue::default()
                        },
                    );
                } else {
                    if s.locks.contains_key(&(rw, a)) {
                        return Err(BUSY);
                    }
                    word(h, a, 0)?;
                    s.locks.insert(
                        (rw, a),
                        Lock {
                            kind,
                            ..Lock::default()
                        },
                    );
                }
            }
            "pthread_mutex_destroy" | "pthread_rwlock_destroy" => {
                let m = s.mutex(h, a, rw)?;
                if m.waiting != 0 || m.owner.is_some() || !m.readers.is_empty() {
                    return Err(BUSY);
                }
                word(h, a, DEAD)?;
                s.locks.remove(&(rw, a));
            }
            "pthread_mutex_unlock" | "pthread_rwlock_unlock" => return s.unlock(h, a, rw, false),
            "pthread_mutex_lock"
            | "pthread_mutex_trylock"
            | "pthread_rwlock_rdlock"
            | "pthread_rwlock_tryrdlock"
            | "pthread_rwlock_wrlock"
            | "pthread_rwlock_trywrlock" => {
                return self.lock(s, h, a, rw, name.ends_with("rdlock"), name.contains("try"))
            }
            "pthread_cond_destroy" => {
                if !s.queue(h, a)?.waiters.is_empty() {
                    return Err(BUSY);
                }
                word(h, a, DEAD)?;
                s.queues.remove(&key);
            }
            "pthread_cond_signal" | "pthread_cond_broadcast" => {
                s.queue(h, a)?.wake(if name.ends_with("signal") {
                    1
                } else {
                    usize::MAX
                });
            }
            "pthread_cond_wait" | "pthread_cond_timedwait" => {
                let clock = s.queue(h, a)?.clock;
                let until = if name == "pthread_cond_timedwait" {
                    Some(deadline(
                        h,
                        c,
                        Some(if clock == 1 {
                            Clock::Monotonic
                        } else {
                            Clock::Realtime
                        }),
                    )?)
                } else {
                    None
                };
                return self.wait(s, h, key, b, until);
            }
            _ => return Err(INVALID),
        }
        Ok(0)
    }
    pub fn query(&self, op: u32) -> usize {
        let mut s = self.0.lock().unwrap();
        match op {
            0 | 1 => s.locks.keys().filter(|k| k.0 == (op == 1)).count(),
            2 | 3 => s.attrs.keys().filter(|k| k.0 == (op == 3)).count(),
            4 => s.queues.keys().filter(|k| !k.0).count(),
            5 => s
                .queues
                .iter()
                .filter(|(k, _)| k.0)
                .map(|(_, q)| q.waiters.len())
                .sum(),
            7 => {
                // Process exit is terminal. Prevent a worker that races
                // cancellation from parking after the wake has passed.
                s.exiting = true;
                let mut count = 0;
                for lock in s.locks.values() {
                    lock.available.notify_all();
                    count += lock.waiting;
                }
                for sem in s.sems.values() {
                    sem.available.notify_all();
                    count += sem.waiting;
                }
                count
                    + s.queues
                        .values_mut()
                        .map(|q| q.wake(usize::MAX))
                        .sum::<usize>()
            }
            6 => s
                .queues
                .iter_mut()
                .filter(|(k, _)| !k.0)
                .map(|(_, q)| q.wake(usize::MAX))
                .sum(),
            _ => 0,
        }
    }
    pub fn describe(&self, h: &Host, futex: bool) -> String {
        let s = self.0.lock().unwrap();
        let mut rows = Vec::new();
        if futex {
            for (&(is_futex, a), q) in &s.queues {
                if is_futex && !q.waiters.is_empty() {
                    rows.push(format!(
                        "address={a:x} waiters={} word={:?}",
                        q.waiters.len(),
                        h.read_u32(a)
                    ))
                }
            }
        } else {
            for (&(rw, a), m) in &s.locks {
                if m.waiting > 0 {
                    rows.push(format!(
                        "{}={a:x} owner={:?} waiting={}",
                        if rw { "rwlock" } else { "mutex" },
                        m.owner,
                        m.waiting
                    ))
                }
            }
        }
        if rows.is_empty() {
            "none".into()
        } else {
            rows.join(" | ")
        }
    }
}
pub fn dispatch(c: &mut Call, name: &str) -> Outcome {
    let a = c.x(0);
    let domain = c.host.domain().ok_or("missing synchronization domain")?;
    let status = domain
        .call(c.host, name, a, c.x(1), c.x(2))
        .err()
        .unwrap_or(0);
    if name.starts_with("sem_") && status != 0 {
        c.host.set_errno(status);
        return c.ret_int(-1);
    }
    c.trace = Some(format!(
        "trace:sync-{name}-{}-status{status}",
        c.host.describe(a, 4)
    ));
    c.ret_int(status)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::Guest;

    #[test]
    fn signal_is_not_saved_and_timeout_relocks() {
        let g = Guest::new();
        let h = &g.runtime.host;
        let d = Domain::default();
        let (cv, m, time) = (g.data, g.data + 64, g.data + 128);
        assert_eq!(d.call(h, "pthread_cond_signal", cv, 0, 0), Ok(0));
        assert_eq!(d.call(h, "pthread_mutex_lock", m, 0, 0), Ok(0));
        assert_eq!(
            d.call(h, "pthread_cond_timedwait", cv, m, time),
            Err(TIMEOUT)
        );
        assert_eq!(d.call(h, "pthread_mutex_destroy", m, 0, 0), Err(BUSY));
        assert_eq!(d.call(h, "pthread_mutex_unlock", m, 0, 0), Ok(0));
        assert_eq!(d.call(h, "pthread_mutex_destroy", m, 0, 0), Ok(0));
        assert_eq!(d.call(h, "pthread_cond_destroy", cv, 0, 0), Ok(0));
    }

    #[test]
    fn futex_compare_and_timeout_leave_no_waiters() {
        let g = Guest::new();
        let h = &g.runtime.host;
        let d = Domain::default();
        assert_eq!(d.futex(h, g.data, false, 1, 0), Err(AGAIN));
        assert_eq!(d.futex(h, g.data, false, 0, g.data + 16), Err(TIMEOUT));
        assert_eq!(d.futex(h, g.data, true, 1, 0), Ok(0));
        assert_eq!(d.futex(h, g.data + 1, true, 1, 0), Err(INVALID));
        assert_eq!(d.futex(h, 0, true, 1, 0), Err(14));
        assert_eq!(d.query(5), 0);
    }
}

#[cfg(all(test, unix))]
#[test]
fn exit_prevents_late_parking() {
    let g = crate::testing::Guest::new();
    let d = Domain::default();
    let h = &g.runtime.host;
    let a = g.data;
    assert_eq!(d.call(h, "sem_init", a, 0, 0), Ok(0));
    assert_eq!(d.call(h, "sem_trywait", a, 0, 0), Err(AGAIN));
    assert_eq!(d.query(7), 0);
    assert_eq!(d.call(h, "sem_wait", a, 0, 0), Err(4));
    assert_eq!(d.futex(h, a + 32, false, 0, 0), Err(4));
}
