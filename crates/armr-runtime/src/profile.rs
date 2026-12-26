//! Profile lifetime and guest callback order. Guest code may call back into
//! the runtime, so no state lock is held when entering the CPU session.
use crate::{Outcome, Runtime};
use armr_bionic::atexit::Finalizer;
use std::{
    sync::{Mutex, OnceLock},
    thread::{self, ThreadId},
};
const OWNER: &str = "profile runtime main session belongs to its load thread";
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Phase {
    #[default]
    New,
    Loading,
    Loaded,
    Initializing,
    Ready,
    Closed,
}
#[derive(Default)]
pub struct Profile {
    phase: Mutex<Phase>,
    owner: OnceLock<ThreadId>,
    initializers: OnceLock<Vec<u64>>,
}
impl Profile {
    pub fn begin(&self, config: [u64; 8]) -> Outcome {
        let mut phase = self.phase.lock().unwrap();
        match *phase {
            Phase::New => *phase = Phase::Loading,
            Phase::Loading | Phase::Closed => {
                return Err("profile runtime load already failed".into())
            }
            _ => return Err("profile runtime is already loaded".into()),
        }
        let [root, heap, imports, stack, budget, allocation, offset, width] = config;
        let watch = (allocation == 0 && offset == 0 && width == 0)
            || ((1..=8).contains(&width)
                && offset
                    .checked_add(width)
                    .is_some_and(|end| end <= allocation));
        if root == 0 || heap == 0 || imports == 0 || stack < 4096 || budget == 0 || !watch {
            return Err("profile runtime configuration is invalid".into());
        }
        Ok(())
    }
    pub fn loaded(&self, addresses: &[u64]) -> Outcome {
        let mut state = self.phase.lock().unwrap();
        if *state != Phase::Loading {
            return Err("profile runtime is not loading".into());
        }
        self.initializers
            .set(addresses.to_vec())
            .map_err(|_| "duplicate initializer list")?;
        self.owner
            .set(thread::current().id())
            .map_err(|_| "duplicate load thread")?;
        *state = Phase::Loaded;
        Ok(())
    }
    pub fn owner(&self) -> bool {
        self.owner.get() == Some(&thread::current().id())
    }
    pub fn count(&self) -> usize {
        self.initializers.get().map_or(0, Vec::len)
    }
    pub fn is_loaded(&self) -> bool {
        matches!(
            *self.phase.lock().unwrap(),
            Phase::Loaded | Phase::Initializing | Phase::Ready
        )
    }
    pub fn ready(&self) -> bool {
        *self.phase.lock().unwrap() == Phase::Ready
    }
    pub fn main(&self) -> Outcome {
        if !self.ready() {
            return Err("profile runtime is not initialized for calls".into());
        }
        if !self.owner() {
            return Err(OWNER.into());
        }
        Ok(())
    }
    pub fn initialize(&self, mut call: impl FnMut(usize, u64) -> Outcome) -> Outcome {
        {
            let mut phase = self.phase.lock().unwrap();
            match *phase {
                Phase::Ready | Phase::Initializing => {
                    return Err("profile initializers already attempted".into())
                }
                Phase::Loaded => (),
                _ => return Err("profile runtime is not loaded".into()),
            }
            if !self.owner() {
                return Err(OWNER.into());
            }
            *phase = Phase::Initializing
        }
        for (index, &address) in self.initializers.get().unwrap().iter().enumerate() {
            call(index, address).map_err(|e| {
                format!("profile initializer {index} at addr {address:#x} failed: {e}")
            })?;
        }
        *self.phase.lock().unwrap() = Phase::Ready;
        Ok(())
    }
    pub fn close(&self) {
        *self.phase.lock().unwrap() = Phase::Closed
    }
}

pub fn finalize(
    rt: &Runtime,
    exit: bool,
    mut invoke: impl FnMut(Finalizer, bool) -> Outcome,
) -> Outcome {
    if exit {
        rt.at_exit.lock().discard_for_process_exit();
        return Ok(());
    }
    for index in 0.. {
        let next = rt.at_exit.lock().next_pending();
        let Some(f) = next else { break };
        if index == 1 << 20 {
            return Err("profile finalizers exceeded the bounded call count".into());
        }
        invoke(f, false).map_err(|e| format!("profile finalizer {index}{e}"))?;
        if !rt.at_exit.lock().complete(f) {
            return Err("profile finalizer completion state is invalid".into());
        }
    }
    let id = rt
        .host
        .threads()
        .and_then(|t| t.storage())
        .ok_or("profile runtime is not attached")?;
    let tls = rt.host.tls().ok_or("profile TLS unavailable")?;
    tls.finalize(id, |function, argument| {
        invoke(
            Finalizer {
                function,
                argument,
                dso: 0,
            },
            true,
        )
        .map_err(|e| format!("profile TLS destructor at {function:#x} failed: {e}"))
    })?;
    if tls.destructors(id, false) != 0 {
        return Err("profile TLS destructors exceeded the bounded pass count".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ownership_and_failed_initialization_are_sticky() {
        let p = Profile::default();
        p.begin([1, 1, 1, 4096, 1, 0, 0, 0]).unwrap();
        p.loaded(&[9, 12]).unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| assert!(p.initialize(|_, _| unreachable!()).is_err()));
        });
        let mut calls = vec![];
        let failure = p.initialize(|_, addr| {
            calls.push(addr);
            if addr == 12 {
                return Err("guest error".into());
            }
            Ok(())
        });
        assert!(failure.unwrap_err().contains("initializer 1 at addr 0xc"));
        assert_eq!(calls, [9, 12]);
        assert!(p.initialize(|_, _| unreachable!()).is_err());
        assert!(p.main().is_err());
    }
}
