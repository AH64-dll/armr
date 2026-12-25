//! Virtual guest signal metadata. The predecessor records masks/actions and
//! alternate stacks but explicitly does not deliver guest signals. Preserve
//! that boundary: no host signal, host callback or fake delivery.
use crate::{tls::Threads, Errno, GuestMemory, Return};
use std::collections::BTreeMap;
pub(crate) const NAMES: &[&str] = &[
    "sigemptyset",
    "sigfillset",
    "sigaddset",
    "sigdelset",
    "sigismember",
    "sigaltstack",
    "pthread_sigmask",
    "sigprocmask",
    "pthread_kill",
    "sigaction",
];
const KILL: i32 = 9;
const STOP: i32 = 19;
const UNMASKABLE: u64 = (1u64 << (KILL - 1)) | (1u64 << (STOP - 1));
const STACK_SIZE: usize = 24;
const ACTION_SIZE: usize = 32;
fn mask_bit(signal: i32) -> Result<u64, Errno> {
    if (1..=64).contains(&signal) {
        Ok(1u64 << (signal - 1))
    } else {
        Err(Errno::INVAL)
    }
}
fn read_u64(mem: &impl GuestMemory, addr: u64) -> Result<u64, Errno> {
    let mut b = [0; 8];
    mem.read(addr, &mut b)?;
    Ok(u64::from_le_bytes(b))
}
fn disabled_stack() -> [u8; STACK_SIZE] {
    let mut b = [0; STACK_SIZE];
    b[8..12].copy_from_slice(&2i32.to_le_bytes());
    b
}
#[derive(Default)]
pub(crate) struct Signals {
    actions: BTreeMap<i32, [u8; ACTION_SIZE]>,
}
impl Signals {
    /// Actual mapped dispatch validates the target's original TLS receipt,
    /// not merely a numeric pthread_t retained in the logical registry.
    pub(crate) fn call_mapped(
        &mut self,
        tid: u32,
        threads: &mut Threads,
        name: &str,
        a: [u64; 6],
        mem: &mut armr_memory::AddressSpace,
    ) -> Return {
        if name == "pthread_kill"
            && (0..=64).contains(&(a[1] as i32))
            && !threads.storage_matches(a[0], mem)
        {
            return Return::from_pthread(Err(Errno(3)));
        }
        self.call(tid, threads, name, a, mem)
    }
    pub(crate) fn call(
        &mut self,
        tid: u32,
        threads: &mut Threads,
        name: &str,
        a: [u64; 6],
        mem: &mut impl GuestMemory,
    ) -> Return {
        let outcome = (|| -> Result<u64, Errno> {
            match name {
                "sigemptyset" | "sigfillset" => {
                    let bits = if name == "sigemptyset" { 0 } else { u64::MAX };
                    mem.write(a[0], &bits.to_le_bytes())?;
                    Ok(0)
                }
                "sigaddset" | "sigdelset" | "sigismember" => {
                    let bit = mask_bit(a[1] as i32)?;
                    let bits = read_u64(mem, a[0])?;
                    if name == "sigismember" {
                        return Ok(u64::from(bits & bit != 0));
                    }
                    let bits = if name == "sigaddset" {
                        bits | bit
                    } else {
                        bits & !bit
                    };
                    mem.write(a[0], &bits.to_le_bytes())?;
                    Ok(0)
                }
                "sigprocmask" | "pthread_sigmask" => {
                    let old = threads.signal_mask(tid)?;
                    let new = if a[1] == 0 {
                        None
                    } else {
                        let how = a[0] as i32;
                        if !(0..=2).contains(&how) {
                            return Err(Errno::INVAL);
                        }
                        let set = read_u64(mem, a[1])?;
                        Some(
                            match how {
                                0 => old | set,
                                1 => old & !set,
                                _ => set,
                            } & !UNMASKABLE,
                        )
                    };
                    if a[2] != 0 {
                        mem.write(a[2], &old.to_le_bytes())?;
                    }
                    if let Some(new) = new {
                        threads.set_signal_mask(tid, new)?;
                    }
                    Ok(0)
                }
                "pthread_kill" => {
                    let signal = a[1] as i32;
                    if !(0..=64).contains(&signal) {
                        return Err(Errno::INVAL);
                    }
                    if !threads.has_storage(a[0]) {
                        return Err(Errno(3));
                    }
                    if signal == 0 {
                        Ok(0)
                    } else {
                        Err(Errno::NOTSUP)
                    }
                }
                "sigaction" => {
                    let signal = a[0] as i32;
                    if !(1..=64).contains(&signal) || a[1] != 0 && matches!(signal, KILL | STOP) {
                        return Err(Errno::INVAL);
                    }
                    let mut requested = [0; ACTION_SIZE];
                    if a[1] != 0 {
                        mem.read(a[1], &mut requested)?;
                    }
                    let previous = self
                        .actions
                        .get(&signal)
                        .copied()
                        .unwrap_or([0; ACTION_SIZE]);
                    if a[2] != 0 {
                        mem.write(a[2], &previous)?;
                    }
                    // Store only guest-owned opaque bytes. No pointer in this
                    // metadata is cast into a native callback or delivered.
                    if a[1] != 0 {
                        self.actions.insert(signal, requested);
                    }
                    Ok(0)
                }
                "sigaltstack" => {
                    let mut requested = [0; STACK_SIZE];
                    let mut enable = false;
                    if a[0] != 0 {
                        mem.read(a[0], &mut requested)?;
                        let flags = i32::from_le_bytes(requested[8..12].try_into().unwrap());
                        let pad = u32::from_le_bytes(requested[12..16].try_into().unwrap());
                        if !matches!(flags, 0 | 2) || pad != 0 {
                            return Err(Errno::INVAL);
                        }
                        if flags == 0 {
                            let addr = u64::from_le_bytes(requested[..8].try_into().unwrap());
                            let size = usize::try_from(u64::from_le_bytes(
                                requested[16..24].try_into().unwrap(),
                            ))
                            .map_err(|_| Errno::FAULT)?;
                            if addr == 0 || size == 0 {
                                return Err(Errno::FAULT);
                            }
                            // Check whole range, including holes, rather than
                            // the predecessor's two endpoint probe.
                            mem.check_read(addr, size)?;
                            mem.check_write(addr, size)?;
                            enable = true;
                        }
                    }
                    if a[1] != 0 {
                        let old = threads.signal_stack(tid)?.unwrap_or_else(disabled_stack);
                        mem.write(a[1], &old)?;
                    }
                    if a[0] != 0 {
                        threads.set_signal_stack(tid, enable.then_some(requested))?;
                    }
                    Ok(0)
                }
                _ => unreachable!(),
            }
        })();
        if matches!(name, "pthread_sigmask" | "pthread_kill") {
            Return::from_pthread(outcome)
        } else {
            Return::from_libc(outcome)
        }
    }
}
