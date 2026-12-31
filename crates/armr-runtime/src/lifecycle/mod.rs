//! Guest pthread attributes and one-time initialization.
pub(crate) mod bionic;
pub mod sort;
pub mod workers;
use crate::{Call, Host, Outcome};
use std::{
    collections::HashMap,
    sync::{Condvar, Mutex},
    thread::{self, ThreadId},
};

const INVALID: u64 = 22;
const FAULT: u64 = 14;
const DEADLOCK: u64 = 35;

#[derive(Default)]
pub struct Once {
    owners: Mutex<HashMap<u64, ThreadId>>,
    changed: Condvar,
}
impl Once {
    fn run(
        &self,
        h: &Host,
        address: u64,
        routine: u64,
        invoke: impl FnOnce() -> Outcome,
    ) -> Result<u64, String> {
        if address == 0 || address % 4 != 0 || routine == 0 {
            return Err("pthread_once arguments are invalid".into());
        }
        let trace = std::env::var_os("ISOMR_TRACE_ONCE").is_some_and(|v| v == "1");
        let current = thread::current().id();
        let mut owners = self.owners.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match h.read_u32(address) {
                Some(2) => return Ok(0),
                Some(0 | 1) => (),
                _ => return Err("pthread_once state is invalid".into()),
            }
            match owners.get(&address) {
                Some(owner) if *owner == current => return Ok(DEADLOCK),
                Some(_) => owners = self.changed.wait(owners).unwrap_or_else(|e| e.into_inner()),
                None => break,
            }
        }
        if !h.write_u32(address, 1) {
            return Err("pthread_once could not write running state".into());
        }
        owners.insert(address, current);
        drop(owners);
        if trace {
            crate::log(&format!(
                "ISOMR_ONCE enter ctl=0x{address:x} fn=0x{routine:x}"
            ))
        }
        let result = invoke();
        let mut owners = self.owners.lock().unwrap_or_else(|e| e.into_inner());
        let written = h.write_u32(address, if result.is_ok() { 2 } else { 0 });
        owners.remove(&address);
        drop(owners);
        self.changed.notify_all();
        if trace {
            crate::log(&format!(
                "ISOMR_ONCE ran ctl=0x{address:x} fn=0x{routine:x} ok={}",
                u8::from(result.is_ok())
            ))
        }
        result?;
        if !written {
            return Err("pthread_once could not write completed state".into());
        }
        Ok(0)
    }
}

// Android LP64 pthread_attr_t has 56 bytes. Host scheduling remains under
// runtime control, but the requested guest values must round-trip.
fn attributes(h: &Host, name: &str, a: u64, b: u64, c: u64) -> u64 {
    let attr = if name == "pthread_getattr_np" { b } else { a };
    if attr == 0 || attr.checked_add(55).is_none() {
        return INVALID;
    }
    let ok = match name {
        "pthread_attr_init" => h.write(a, &[0; 56]),
        "pthread_attr_destroy" => true,
        "pthread_attr_setdetachstate" if b as u32 <= 1 => {
            let Some(flags) = h.read_u32(a) else {
                return FAULT;
            };
            h.write_u32(a, (flags & !1) | b as u32)
        }
        "pthread_attr_setstacksize" if b >= 16384 => h.write_u64(a + 16, b),
        "pthread_getattr_np" => {
            let (base, size) = h.stack_bounds();
            let mut bytes = [0; 56];
            bytes[8..16].copy_from_slice(&base.to_le_bytes());
            bytes[16..24].copy_from_slice(&size.to_le_bytes());
            h.write(b, &bytes)
        }
        "pthread_attr_getstack" => {
            let (Some(base), Some(size)) = (h.read_u64(a + 8), h.read_u64(a + 16)) else {
                return FAULT;
            };
            h.write_u64(b, base) && h.write_u64(c, size)
        }
        "pthread_attr_setschedpolicy" if b as u32 <= 2 => h.write_u32(a + 32, b as u32),
        "pthread_attr_setschedparam" => h.read_u32(b).is_some_and(|p| h.write_u32(a + 36, p)),
        "pthread_attr_getschedparam" | "pthread_attr_getschedpolicy" => {
            let offset = if name.ends_with("policy") { 32 } else { 36 };
            h.read_u32(a + offset).is_some_and(|p| h.write_u32(b, p))
        }
        "pthread_getschedparam" => h.write_u32(b, 0) && h.write_u32(c, 0),
        "pthread_setschedparam" if b as u32 == 0 => match h.read_u32(c) {
            Some(0) => true,
            Some(_) => return INVALID,
            None => return FAULT,
        },
        _ => return INVALID,
    };
    if ok {
        0
    } else {
        FAULT
    }
}

pub fn dispatch(c: &mut Call, name: &str) -> Outcome {
    let (h, a, b, d) = (c.host, c.x(0), c.x(1), c.x(2));
    let result = match name {
        "pthread_create" => h.workers()?.create(a, b, d, c.x(3)),
        "pthread_join" => h.workers()?.join(a, b),
        "pthread_detach" => h.workers()?.detach(a),
        "qsort" => {
            h.workers()?.sort.run(h, a, b, d, c.x(3))?;
            0
        }
        "bsearch" => sort::search(h, a, b, d, c.x(3), c.x(4))?,
        "pthread_once" => c
            .runtime
            .once
            .run(h, a, b, || h.executor()?.invoke(b, 0, 0).map(|_| ()))?,
        _ => attributes(h, name, a, b, d),
    };
    c.ret(result)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::Guest;
    #[test]
    fn once_retries_failure_rejects_recursion_and_observes_reuse() {
        let g = Guest::new();
        let h = &g.runtime.host;
        let once = Once::default();
        let run = |cb: fn() -> Outcome| once.run(h, g.data, 8, cb);
        assert!(run(|| Err("failed".into())).is_err());
        assert_eq!(h.read_u32(g.data), Some(0));
        assert_eq!(
            once.run(h, g.data, 8, || {
                assert_eq!(run(|| unreachable!()), Ok(DEADLOCK));
                Ok(())
            }),
            Ok(0)
        );
        assert_eq!(run(|| unreachable!()), Ok(0));
        assert!(h.write_u32(g.data, 0));
        assert_eq!(run(|| Ok(())), Ok(0));
    }

    #[test]
    fn attributes_round_trip_and_preserve_canary() {
        let g = Guest::new();
        let h = &g.runtime.host;
        let a = g.data;
        let op = |name, b, c| attributes(h, name, a, b, c);
        assert!(h.write(a, &[0xff; 64]));
        assert_eq!(op("pthread_attr_init", 0, 0), 0);
        assert_eq!(h.read_u64(a + 56), Some(u64::MAX));
        assert_eq!(op("pthread_attr_setstacksize", 128, 0), INVALID);
        assert_eq!(op("pthread_attr_setstacksize", 65536, 0), 0);
        assert_eq!(op("pthread_attr_getstack", a + 64, a + 72), 0);
        assert_eq!(h.read_u64(a + 72), Some(65536));
        assert_eq!(op("pthread_attr_setschedpolicy", 2, 0), 0);
        assert_eq!(op("pthread_attr_getschedpolicy", a + 80, 0), 0);
        assert_eq!(h.read_u32(a + 80), Some(2));
    }
}
