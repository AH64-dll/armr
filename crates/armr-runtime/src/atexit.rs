//! Destructors of static and thread-local C++ objects. The runtime runs them
//! when it shuts the guest down, one at a time through `armr_rt_finalizer_*`.
use crate::call::{Call, Outcome};
use armr_bionic::atexit::{Finalizer, Finalizers};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub struct AtExit(Mutex<Finalizers>);

impl Default for AtExit {
    fn default() -> Self {
        Self(Mutex::new(Finalizers::new(1 << 16)))
    }
}
impl AtExit {
    pub fn lock(&self) -> MutexGuard<'_, Finalizers> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `__cxa_atexit(function, argument, dso)`. Thread-local destructors come
/// here too: they run at shutdown, because no step runs at thread exit.
pub fn register(c: &mut Call) -> Outcome {
    let done = c.runtime.at_exit.lock().register(Finalizer {
        function: c.x(0),
        argument: c.x(1),
        dso: c.x(2),
    });
    c.ret_int(if done { 0 } else { -1 })
}
