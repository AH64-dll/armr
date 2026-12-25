//! Guest-only environment; never reads, writes, or exposes the host environment.
use crate::{DispatchError, Errno, Return};
use armr_memory::{heap::GuestHeap, AddressSpace, Fault};
use std::collections::BTreeMap;
pub(crate) const NAMES: &[&str] = &["getenv", "setenv", "unsetenv", "clearenv"];
const KEY_LIMIT: usize = 4096;
const VALUE_LIMIT: usize = 65536;
#[derive(Clone, Copy)]
struct Value {
    address: u64,
    bytes: usize,
    allocation: u64,
}
#[derive(Default)]
pub(crate) struct Environment {
    entries: BTreeMap<Vec<u8>, Value>,
    bytes: usize,
}
fn cstr(m: &AddressSpace, addr: u64, max: usize) -> Result<Vec<u8>, Errno> {
    if addr == 0 {
        return Err(Errno::FAULT);
    }
    let mut v = Vec::new();
    for i in 0..max {
        let mut byte = [0];
        m.read(addr.checked_add(i as u64).ok_or(Errno::FAULT)?, &mut byte)
            .map_err(|_| Errno::FAULT)?;
        if byte[0] == 0 {
            return Ok(v);
        }
        v.push(byte[0]);
    }
    Err(Errno::OVERFLOW)
}
fn name_ok(n: &[u8]) -> bool {
    !n.is_empty() && n.len() < KEY_LIMIT && !n.iter().any(|&b| b == b'=' || b == 0)
}
impl Environment {
    fn check(m: &AddressSpace, v: Value) -> Result<(), Fault> {
        if m.allocation_id(v.address, v.bytes)? != v.allocation {
            return Err(Fault::Unmapped);
        }
        m.check_read(v.address, v.bytes)
    }
    /// Values are pinned heap allocations owned by the process environment.
    /// A guest may read returned bytes, but cannot free or resize this storage.
    pub(crate) fn set(
        &mut self,
        m: &mut AddressSpace,
        h: &mut GuestHeap,
        name: &[u8],
        value: &[u8],
        overwrite: bool,
    ) -> Result<(), Errno> {
        if !name_ok(name) || value.len() >= VALUE_LIMIT || value.contains(&0) {
            return Err(Errno::INVAL);
        }
        let old = self.entries.get(name).copied();
        if old.is_some() && !overwrite {
            return Ok(());
        }
        if let Some(v) = old {
            Self::check(m, v).map_err(|_| Errno::FAULT)?;
        }
        let len = value.len() + 1;
        let total = self.bytes - len_of(old) + len;
        if total > 4 * 1024 * 1024 || old.is_none() && self.entries.len() >= 1024 {
            return Err(Errno(12));
        }
        let p = h.pin(m, len as u64).map_err(|_| Errno(12))?;
        let mut bytes = value.to_vec();
        bytes.push(0);
        if let Err(f) = m.write(p, &bytes) {
            let _ = h.unpin(m, p);
            return Err(if f == Fault::Exhausted {
                Errno(12)
            } else {
                Errno::FAULT
            });
        }
        let alloc = m.allocation_id(p, len).map_err(|_| Errno::FAULT)?;
        if let Some(v) = old {
            if h.unpin(m, v.address).is_err() {
                let _ = h.unpin(m, p);
                return Err(Errno::FAULT);
            }
        }
        self.entries.insert(
            name.to_vec(),
            Value {
                address: p,
                bytes: len,
                allocation: alloc,
            },
        );
        self.bytes = total;
        Ok(())
    }
    fn remove(
        &mut self,
        m: &mut AddressSpace,
        h: &mut GuestHeap,
        name: &[u8],
    ) -> Result<(), Errno> {
        if !name_ok(name) {
            return Err(Errno::INVAL);
        }
        if let Some(v) = self.entries.get(name).copied() {
            Self::check(m, v).map_err(|_| Errno::FAULT)?;
            h.unpin(m, v.address).map_err(|_| Errno::FAULT)?;
            self.entries.remove(name);
            self.bytes -= v.bytes;
        }
        Ok(())
    }
    pub(crate) fn run(
        &mut self,
        m: &mut AddressSpace,
        h: &mut GuestHeap,
        name: &str,
        a: [u64; 6],
    ) -> Result<Return, DispatchError> {
        if name == "getenv" {
            let r = (|| {
                let n = cstr(m, a[0], KEY_LIMIT)?;
                if !name_ok(&n) {
                    return Ok(0);
                }
                let Some(v) = self.entries.get(&n).copied() else {
                    return Ok(0);
                };
                Self::check(m, v).map_err(|_| Errno::FAULT)?;
                Ok(v.address)
            })();
            return Ok(match r {
                Ok(x0) => Return {
                    x0,
                    set_errno: None,
                },
                Err(e) => Return {
                    x0: 0,
                    set_errno: Some(e),
                },
            });
        }
        let r = (|| {
            if name == "clearenv" {
                for &v in self.entries.values() {
                    Self::check(m, v).map_err(|_| Errno::FAULT)?;
                }
                let names = self.entries.keys().cloned().collect::<Vec<_>>();
                for n in names {
                    self.remove(m, h, &n)?;
                }
                return Ok(0);
            }
            let n = cstr(m, a[0], KEY_LIMIT)?;
            match name {
                "setenv" => {
                    let value = cstr(m, a[1], VALUE_LIMIT)?;
                    self.set(m, h, &n, &value, a[2] as i32 != 0)?;
                    Ok(0)
                }
                "unsetenv" => {
                    self.remove(m, h, &n)?;
                    Ok(0)
                }
                _ => Err(Errno::NOTSUP),
            }
        })();
        Ok(Return::from_libc(r))
    }
}
fn len_of(v: Option<Value>) -> usize {
    v.map(|x| x.bytes).unwrap_or(0)
}
