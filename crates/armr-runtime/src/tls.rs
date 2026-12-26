//! Per-instance pthread keys and retriable destructor passes.
use crate::{Call, Host, Outcome};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

#[derive(Default)]
struct Values {
    live: BTreeMap<u32, u64>,
    pending: VecDeque<(u64, u64)>,
}
#[derive(Default)]
struct State {
    keys: Vec<Option<u64>>,
    values: BTreeMap<u64, Values>,
}
pub struct Tls {
    limit: usize,
    trace: bool,
    state: Mutex<State>,
}
impl Tls {
    pub fn new(limit: usize, trace: bool) -> Self {
        Self {
            limit: limit.min(u32::MAX as usize),
            trace,
            state: Mutex::default(),
        }
    }
    pub fn create(&self, h: &Host, address: u64, destructor: u64) -> u64 {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let key = s
            .keys
            .iter()
            .position(Option::is_none)
            .unwrap_or(s.keys.len());
        if key >= self.limit {
            return 11;
        }
        if address == 0 || !h.write(address, &(key as u32).to_le_bytes()) {
            return 14;
        }
        if key == s.keys.len() {
            s.keys.push(None)
        }
        s.keys[key] = Some(destructor);
        0
    }
    pub fn delete(&self, key: u32) -> u64 {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.keys
            .get_mut(key as usize)
            .and_then(Option::take)
            .is_none()
        {
            return 22;
        }
        s.values.retain(|_, v| {
            v.live.remove(&key);
            !v.live.is_empty() || !v.pending.is_empty()
        });
        0
    }
    pub fn get(&self, id: u64, key: u32) -> u64 {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let value = s
            .values
            .get(&id)
            .and_then(|v| v.live.get(&key))
            .copied()
            .unwrap_or(0);
        if self.trace
            && id != 0
            && value == 0
            && s.values.values().any(|v| v.live.contains_key(&key))
        {
            crate::log(&format!(
                "ISOMR_TLS_TRACE getspecific-null key={key} handle=0x{id:x} set-elsewhere"
            ));
        }
        value
    }
    pub fn set(&self, id: u64, key: u32, value: u64) -> u64 {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if id == 0 || !s.keys.get(key as usize).is_some_and(Option::is_some) {
            return 22;
        }
        if self.trace {
            crate::log(&format!(
                "ISOMR_TLS_TRACE setspecific key={key} handle=0x{id:x} value=0x{value:x}"
            ))
        }
        if value != 0 {
            s.values.entry(id).or_default().live.insert(key, value);
        } else if let Some(v) = s.values.get_mut(&id) {
            v.live.remove(&key);
        }
        0
    }
    pub fn pass(&self, id: u64) -> VecDeque<(u64, u64)> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let State { keys, values } = &mut *s;
        let Some(v) = values.get_mut(&id) else {
            return VecDeque::new();
        };
        if v.pending.is_empty() {
            v.live.retain(|&key, value| {
                let function = keys[key as usize].unwrap_or(0);
                if function != 0 {
                    v.pending.push_back((function, *value));
                }
                function == 0
            });
            v.pending.make_contiguous().sort_unstable();
        }
        v.pending.clone()
    }
    pub fn complete(&self, id: u64) -> bool {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.values
            .get_mut(&id)
            .and_then(|v| v.pending.pop_front())
            .is_some()
    }
    pub fn destructors(&self, id: u64, discard: bool) -> usize {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(v) = s.values.get(&id) else { return 0 };
        let n = v.pending.len()
            + v.live
                .keys()
                .filter(|&&k| s.keys[k as usize].unwrap_or(0) != 0)
                .count();
        if discard {
            s.values.remove(&id);
        }
        n
    }
    pub fn count(&self, keys: bool) -> usize {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if keys {
            s.keys.iter().flatten().count()
        } else {
            s.values.values().map(|v| v.live.len()).sum()
        }
    }
}
pub fn dispatch(c: &mut Call, name: &str) -> Outcome {
    let tls = c.host.tls().ok_or("guest TLS unavailable")?;
    let id = c.host.threads().and_then(|t| t.storage()).unwrap_or(0);
    let key = c.x(0) as u32;
    c.ret(match name {
        "pthread_key_create" => tls.create(c.host, c.x(0), c.x(1)),
        "pthread_key_delete" => tls.delete(key),
        "pthread_getspecific" => tls.get(id, key),
        "pthread_setspecific" => tls.set(id, key, c.x(1)),
        _ => return Err("unknown TLS import".into()),
    })
}

#[cfg(all(test, unix))]
#[test]
fn destructor_retries_do_not_consume_new_values() {
    let g = crate::testing::Guest::new();
    let t = Tls::new(1, false);
    assert_eq!(t.create(&g.runtime.host, g.data, 10), 0);
    assert_eq!(t.set(1, 0, 99), 0);
    assert_eq!(t.set(2, 0, 42), 0);
    assert_eq!(t.pass(1), [(10, 99)]);
    assert_eq!(t.set(1, 0, 88), 0);
    assert_eq!(t.pass(1), [(10, 99)]);
    assert_eq!(t.destructors(1, false), 2);
    assert!(t.complete(1));
    assert_eq!(t.pass(1), [(10, 88)]);
    assert_eq!(t.get(2, 0), 42);
    assert_eq!(t.delete(0), 0);
    assert_eq!(t.create(&g.runtime.host, g.data, 11), 0);
    assert_eq!(t.get(2, 0), 0);
    assert_eq!(t.destructors(1, true), 1);
}
