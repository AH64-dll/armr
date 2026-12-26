//! Keep one warm JIT per guest thread and call convention. A recursive
//! import must never wait for the outer call's suspended JIT.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, TryLockError},
};
type Slot<T> = Arc<Mutex<Option<T>>>;
pub struct Pool<T>(Mutex<HashMap<(u64, bool), Slot<T>>>);
impl<T> Default for Pool<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}
impl<T> Pool<T> {
    pub fn with<R>(
        &self,
        thread: u64,
        attached: bool,
        call: impl FnOnce(&mut Option<T>, bool) -> R,
    ) -> R {
        let slot = self
            .0
            .lock()
            .unwrap()
            .entry((thread, attached))
            .or_default()
            .clone();
        let result = match slot.try_lock() {
            Ok(mut cached) => call(&mut cached, true),
            Err(TryLockError::WouldBlock) => call(&mut None, false),
            Err(TryLockError::Poisoned(_)) => panic!("session callback panicked"),
        };
        result
    }
    pub fn detach(&self, thread: u64) {
        // Release native resources outside the index lock. An active
        // invocation keeps its slot alive, even if the handle is reused.
        let mut index = self.0.lock().unwrap();
        let removed = [
            index.remove(&(thread, false)),
            index.remove(&(thread, true)),
        ];
        drop(index);
        drop(removed);
    }
    pub fn clear(&self) {
        let slots = std::mem::take(&mut *self.0.lock().unwrap());
        drop(slots);
    }
}
#[test]
fn recursion_and_detach_do_not_replace_a_live_session() {
    let pool = Pool::default();
    pool.with(7, false, |outer, primary| {
        assert!(primary);
        *outer = Some(1);
        pool.with(7, false, |nested, primary| {
            assert!(!primary);
            *nested = Some(2)
        });
        pool.with(7, true, |attached, primary| {
            assert!(primary);
            *attached = Some(3)
        });
        assert_eq!(*outer, Some(1));
    });
    pool.with(7, false, |outer, _| {
        assert_eq!(*outer, Some(1));
        pool.detach(7);
        pool.with(7, false, |new, primary| {
            assert!(primary && new.is_none());
            *new = Some(4)
        });
    });
    pool.with(7, false, |s, _| assert_eq!(*s, Some(4)));
    pool.with(7, true, |s, _| assert!(s.is_none()));
}

/// Dynarmic's global exclusive monitor indexes reservations by processor.
/// Clear the old reservation before publishing a processor as available.
pub struct Processors(Mutex<Vec<bool>>);
impl Processors {
    pub fn new(n: usize) -> Self {
        Self(Mutex::new(vec![false; n]))
    }
    pub fn acquire(&self) -> Option<usize> {
        let mut used = self.0.lock().unwrap();
        let id = used.iter().position(|&busy| !busy)?;
        used[id] = true;
        Some(id)
    }
    pub fn release(&self, id: usize, clear: impl FnOnce()) {
        let mut used = self.0.lock().unwrap();
        if let Some(busy @ true) = used.get_mut(id) {
            clear();
            *busy = false;
        }
    }
}
#[test]
fn monitor_exhaustion_and_reuse() {
    let slots = Processors::new(2);
    assert_eq!(slots.acquire(), Some(0));
    assert_eq!(slots.acquire(), Some(1));
    assert_eq!(slots.acquire(), None);
    let mut cleared = false;
    slots.release(0, || cleared = true);
    slots.release(0, || panic!("duplicate clear"));
    assert!(cleared);
    assert_eq!(slots.acquire(), Some(0));
}
