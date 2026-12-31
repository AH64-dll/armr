//! One lazy guest callback thread per native audio adapter. The foreign
//! adapter owns the JIT, heap and audio session until after join returns.
//! No lock is held across a guest callback or while joining an OS thread.
use std::{
    ffi::c_void,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    thread::{self, JoinHandle},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    New,
    Attaching,
    Ready,
    Ended,
}

struct State {
    phase: Phase,
    sealed: bool,
    joining: bool,
    handle: Option<JoinHandle<()>>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, guard: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed.wait(guard).unwrap_or_else(|e| e.into_inner())
    }

    fn attached(&self) {
        let mut s = self.lock();
        if s.phase == Phase::Attaching && !s.sealed {
            s.phase = Phase::Ready;
        }
        self.changed.notify_all();
    }
}

pub struct AudioWorker(Arc<Shared>);

impl AudioWorker {
    fn new() -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                phase: Phase::New,
                sealed: false,
                joining: false,
                handle: None,
            }),
            changed: Condvar::new(),
        }))
    }

    fn start(&self, entry: impl FnOnce(&Shared) + Send + 'static) -> bool {
        let mut s = self.0.lock();
        if s.sealed || s.phase == Phase::Ended {
            return false;
        }
        if s.phase == Phase::New {
            let shared = Arc::clone(&self.0);
            s.phase = Phase::Attaching;
            let handle = thread::Builder::new()
                .name("armr-aaudio".into())
                .spawn(move || {
                    let _ = catch_unwind(AssertUnwindSafe(|| entry(&shared)));
                    let mut s = shared.lock();
                    s.phase = Phase::Ended;
                    shared.changed.notify_all();
                });
            match handle {
                Ok(h) => s.handle = Some(h),
                Err(_) => {
                    s.phase = Phase::Ended;
                    self.0.changed.notify_all();
                    return false;
                }
            }
        }
        while !s.sealed && s.phase == Phase::Attaching {
            s = self.0.wait(s);
        }
        !s.sealed && s.phase == Phase::Ready
    }

    fn seal(&self) {
        let mut s = self.0.lock();
        s.sealed = true;
        self.0.changed.notify_all();
    }

    fn join(&self) {
        let mut s = self.0.lock();
        s.sealed = true;
        self.0.changed.notify_all();
        while s.joining {
            s = self.0.wait(s);
        }
        let Some(h) = s.handle.take() else {
            return;
        };
        s.joining = true;
        drop(s);
        let _ = h.join();
        let mut s = self.0.lock();
        s.joining = false;
        s.phase = Phase::Ended;
        self.0.changed.notify_all();
    }
}

type Entry = unsafe extern "C" fn(*mut c_void, *const c_void);
struct Borrowed(*mut c_void);
// SAFETY: the native owner promises its host context is usable on exactly this
// managed thread. It joins that thread before releasing any native fields.
unsafe impl Send for Borrowed {}
impl Borrowed {
    unsafe fn run(self, f: Entry, shared: &Shared) {
        // SAFETY: lifetime/ownership is guaranteed by start's host contract.
        unsafe { f(self.0, (shared as *const Shared).cast()) };
    }
}

#[no_mangle]
pub extern "C" fn armr_aaudio_worker_new_v1() -> *mut AudioWorker {
    Box::into_raw(Box::new(AudioWorker::new()))
}

/// # Safety
/// w points to a live worker. ctx and entry remain valid until join returns.
/// entry must return when host cancellation wakes it and must not unwind.
#[no_mangle]
pub unsafe extern "C" fn armr_aaudio_worker_start_v1(
    w: *const AudioWorker,
    ctx: *mut c_void,
    entry: Option<Entry>,
) -> i32 {
    let (Some(w), Some(f)) = (unsafe { w.as_ref() }, entry) else {
        return 0;
    };
    if ctx.is_null() {
        return 0;
    }
    let ctx = Borrowed(ctx);
    i32::from(w.start(move |shared| unsafe { ctx.run(f, shared) }))
}

/// # Safety
/// cookie is passed to entry by start_v1 and may be used only synchronously
/// while that entry is executing. Do not save it for future callbacks.
#[no_mangle]
pub unsafe extern "C" fn armr_aaudio_worker_ready_v1(cookie: *const c_void) {
    if let Some(shared) = unsafe { cookie.cast::<Shared>().as_ref() } {
        shared.attached();
    }
}

/// # Safety
/// w is null or a live worker. Seal before cancelling the audio backend.
#[no_mangle]
pub unsafe extern "C" fn armr_aaudio_worker_seal_v1(w: *const AudioWorker) {
    if let Some(w) = unsafe { w.as_ref() } {
        w.seal();
    }
}

/// # Safety
/// w is null or live. Cancel the backend before joining. Never join from
/// within its own callback. Concurrent external join callers are serialized.
#[no_mangle]
pub unsafe extern "C" fn armr_aaudio_worker_join_v1(w: *const AudioWorker) {
    if let Some(w) = unsafe { w.as_ref() } {
        w.join();
    }
}

/// # Safety
/// The sole native owner has joined the worker and excluded all start callers.
/// Do not pass the same non-null pointer twice.
#[no_mangle]
pub unsafe extern "C" fn armr_aaudio_worker_free_v1(w: *mut AudioWorker) {
    if !w.is_null() {
        let owner = unsafe { Box::from_raw(w) };
        owner.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn unmapped_or_early_returning_attachment_fails_stickily() {
        let w = AudioWorker::new();
        assert!(!w.start(|_| {}));
        assert!(!w.start(|_| panic!("must not retry")));
        w.seal();
        w.join();
        w.join();
    }

    #[test]
    fn only_one_entry_runs_and_join_observes_completion() {
        let w = AudioWorker::new();
        let (go, rx) = channel();
        let (done, retired) = channel();
        assert!(w.start(move |s| {
            s.attached();
            rx.recv().unwrap();
            done.send(17).unwrap();
        }));
        assert!(w.start(|_| panic!("must not create another worker")));
        w.seal();
        assert!(!w.start(|_| panic!("admission is closed")));
        go.send(()).unwrap();
        w.join();
        assert_eq!(retired.try_recv(), Ok(17));
    }
}
