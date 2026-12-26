//! Android LP64 signal metadata. No host signal handler is installed.
use crate::{Call, Host, Outcome};
use std::{collections::HashMap, sync::Mutex};

#[derive(Default)]
pub struct Signals {
    stacks: HashMap<u32, [u8; 24]>,
    masks: HashMap<u32, u64>,
    actions: HashMap<i32, [u8; 32]>,
}
impl Signals {
    pub fn count(&self, stacks: bool) -> usize {
        if stacks {
            self.stacks.len()
        } else {
            self.actions.len()
        }
    }
    pub fn detach(&mut self, id: u32) {
        self.masks.remove(&id);
        self.stacks.remove(&id);
    }
}
pub type State = Mutex<Signals>;
fn read<const N: usize>(h: &Host, a: u64) -> Result<[u8; N], i32> {
    let mut bytes = [0; N];
    (a != 0 && h.read(a, &mut bytes)).then_some(bytes).ok_or(14)
}
fn write(h: &Host, a: u64, b: &[u8]) -> Result<(), i32> {
    (a != 0 && h.write(a, b)).then_some(()).ok_or(14)
}
fn update(c: &Call, name: &str) -> Result<i32, i32> {
    let (h, a, b, d) = (c.host, c.x(0), c.x(1), c.x(2));
    let state = h.signals().ok_or(22)?;
    match name {
        "sigemptyset" | "sigfillset" => {
            write(h, a, &[if name == "sigfillset" { 255 } else { 0 }; 8])?
        }
        "sigaddset" | "sigdelset" | "sigismember" => {
            let n = b as i32;
            if !(1..=64).contains(&n) {
                return Err(22);
            }
            let bit = 1u64 << (n - 1);
            let old = u64::from_le_bytes(read(h, a)?);
            if name == "sigismember" {
                return Ok(i32::from(old & bit != 0));
            }
            let new = if name == "sigaddset" {
                old | bit
            } else {
                old & !bit
            };
            write(h, a, &new.to_le_bytes())?;
        }
        "sigaltstack" => {
            let id = h.thread_id().ok_or(22)?;
            let mut disabled = [0; 24];
            disabled[8] = 2;
            let mut request = disabled;
            if a != 0 {
                request = read(h, a)?;
                match u64::from_le_bytes(request[8..16].try_into().unwrap()) {
                    2 => (),
                    0 => {
                        let base = u64::from_le_bytes(request[..8].try_into().unwrap());
                        let size = u64::from_le_bytes(request[16..].try_into().unwrap());
                        let end = base.checked_add(size.checked_sub(1).ok_or(14)?).ok_or(14)?;
                        read::<1>(h, base)?;
                        read::<1>(h, end)?;
                    }
                    _ => return Err(22),
                }
            }
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            if b != 0 {
                write(h, b, s.stacks.get(&id).unwrap_or(&disabled))?
            }
            if a != 0 {
                if request[8] == 2 {
                    s.stacks.remove(&id);
                } else {
                    s.stacks.insert(id, request);
                }
            }
        }
        "sigaction" => {
            let n = a as i32;
            if !(1..=64).contains(&n) || (b != 0 && matches!(n, 9 | 19)) {
                return Err(22);
            }
            let request = if b != 0 { Some(read(h, b)?) } else { None };
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            if d != 0 {
                write(h, d, s.actions.get(&n).unwrap_or(&[0; 32]))?
            }
            if let Some(new) = request {
                s.actions.insert(n, new);
            }
        }
        "pthread_kill" => {
            if !(0..=64).contains(&(b as i32)) {
                return Err(22);
            }
            if !h.threads().is_some_and(|t| t.attached(a)) {
                return Err(3);
            }
            if b as i32 != 0 {
                return Err(95);
            }
        }
        "sigprocmask" | "pthread_sigmask" => {
            let id = h.thread_id().ok_or(22)?;
            let how = a as i32;
            if b != 0 && !(0..=2).contains(&how) {
                return Err(22);
            }
            let set = if b != 0 {
                u64::from_le_bytes(read(h, b)?)
            } else {
                0
            };
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            let old = s.masks.get(&id).copied().unwrap_or(0);
            if d != 0 {
                write(h, d, &old.to_le_bytes())?
            }
            if b != 0 {
                // SIGKILL and SIGSTOP cannot be blocked.
                let new = match how {
                    0 => old | set,
                    1 => old & !set,
                    _ => set,
                } & !((1 << 8) | (1 << 18));
                s.masks.insert(id, new);
            }
        }
        _ => return Err(22),
    }
    Ok(0)
}
pub fn dispatch(c: &mut Call, name: &str) -> Outcome {
    match update(c, name) {
        Ok(v) => c.ret_int(v),
        Err(e) if name.starts_with("pthread_") => c.ret_int(e),
        Err(e) => {
            c.host.set_errno(e);
            c.ret_int(-1)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;
    #[test]
    fn masks_follow_pthread_and_libc_error_conventions() {
        let g = Guest::new();
        let p = g.data;
        assert_eq!(g.call("sigfillset", &[p]), 0);
        assert_eq!(g.call("pthread_sigmask", &[3, p, 0]), 22);
        assert_eq!(g.errno(), 0);
        assert_eq!(g.call("sigprocmask", &[3, p, 0]), u64::MAX);
        assert_eq!(g.errno(), 22);
        assert_eq!(g.call("pthread_sigmask", &[2, p, 0]), 0);
        assert_eq!(g.call("sigprocmask", &[9, 0, p]), 0);
        for n in 1..=64 {
            assert_eq!(g.call("sigismember", &[p, n]), u64::from(n != 9 && n != 19));
        }
    }
    #[test]
    fn rejected_output_does_not_replace_signal_action() {
        let g = Guest::new();
        let p = g.data;
        g.write(p, &[1; 32]);
        assert_eq!(g.call("sigaction", &[10, p, 0]), 0);
        g.write(p, &[2; 32]);
        assert_eq!(g.call("sigaction", &[10, p, 1]), u64::MAX);
        assert_eq!(g.errno(), 14);
        assert_eq!(g.call("sigaction", &[10, 0, p]), 0);
        assert_eq!(g.bytes(p, 32), [1; 32]);
    }
}
