//! Rust-owned native Bionic initialization, admission and staged teardown.
//! Native callbacks perform the actual OS/JNI/audio/GLES operations. No
//! lifecycle lock is held while executing a foreign callback.
use crate::{Outcome, Runtime};
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    New,
    Initializing,
    FailedInit,
    Ready,
    PreparingClose,
    Closing {
        next: u32,
        running: bool,
    },
    Closed,
}
#[derive(Default)]
struct State {
    phase: Phase,
    live: usize,
}
#[derive(Default)]
pub(crate) struct Lifecycle(Mutex<State>);
const STAGES: u32 = 9;
impl Lifecycle {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(crate) fn initialize(&self, run: impl FnOnce() -> Outcome) -> Outcome {
        {
            let mut s = self.lock();
            match s.phase {
                Phase::New => s.phase = Phase::Initializing,
                Phase::FailedInit | Phase::Initializing => {
                    return Err("bionic runtime initialization failed or in progress".into())
                }
                _ => return Err("bionic runtime is already initialized".into()),
            }
        }
        let mut attempt = InitAttempt {
            owner: self,
            ok: false,
        };
        let result = run();
        attempt.ok = result.is_ok();
        result
    }
    pub(crate) fn live(&self, run: impl FnOnce() -> Outcome) -> Outcome {
        {
            let mut s = self.lock();
            match s.phase {
                Phase::Ready => {
                    s.live = s
                        .live
                        .checked_add(1)
                        .ok_or("bionic runtime live-operation budget exhausted")?
                }
                Phase::PreparingClose | Phase::Closing { .. } => {
                    return Err("bionic runtime shutdown is in progress".into())
                }
                _ => return Err("bionic runtime is not initialized".into()),
            }
        }
        let _lease = LiveLease(self);
        run()
    }
    pub(crate) fn shutdown(&self, rt: &Runtime, run: impl FnMut(u32) -> Outcome) -> Outcome {
        let workers = rt.host.workers()?;
        let threads = rt
            .host
            .threads()
            .ok_or("guest thread registry unavailable")?;
        let process_exit = workers.exit_code().is_some();
        self.shutdown_with(process_exit, || {
            if process_exit {
                // No new attachments after a real terminal guest exit.
                // Existing owners remain able to detach.
                threads.close_admission();
                return Ok(());
            }
            let total = workers.count(false);
            let active = workers.count(true);
            let attached = threads.attachment_count();
            let finalizers = rt.at_exit.lock().count();
            let dl = rt.dl.control(&rt.host, 0)?;
            let time = rt.host.time().ok_or("guest time owner unavailable")?.lifecycle(&rt.host, 3)?;
            let dirs = rt.host.filesystem().ok_or("guest filesystem owner unavailable")?.count(2);
            if total != 0 || active != 0 || attached != 0 || finalizers != 0 || dl != 0 || time != 0 || dirs != 0 {
                return Err(format!("bionic runtime ownership remains: threads={total} active={active} attached={attached} time-results={time} directories={dirs} finalizers={finalizers} dl-handles={dl}"));
            }
            // The preceding snapshot is diagnostic. This lock boundary
            // actually excludes a worker or raw attachment racing close.
            workers.seal_orderly(threads)
        }, run)
    }
    fn shutdown_with(
        &self,
        process_exit: bool,
        prepare: impl FnOnce() -> Outcome,
        mut run: impl FnMut(u32) -> Outcome,
    ) -> Outcome {
        let next = {
            let mut s = self.lock();
            match s.phase {
                Phase::Ready if s.live == 0 => {
                    s.phase = Phase::PreparingClose;
                    None
                }
                Phase::Ready => return Err("bionic runtime still has live host operations".into()),
                Phase::Closing {
                    next,
                    running: false,
                } => {
                    s.phase = Phase::Closing {
                        next,
                        running: true,
                    };
                    Some(next)
                }
                Phase::PreparingClose | Phase::Closing { .. } => {
                    return Err("bionic runtime shutdown is already running".into())
                }
                Phase::Closed => return Err("bionic runtime is already shut down".into()),
                _ => return Err("bionic runtime is not initialized".into()),
            }
        };
        let mut attempt = CloseAttempt {
            owner: self,
            next,
            done: false,
        };
        if attempt.next.is_none() {
            prepare()?;
            attempt.next = Some(0);
            self.lock().phase = Phase::Closing {
                next: 0,
                running: true,
            };
        }
        let start = attempt.next.expect("sealed lifecycle");
        for stage in start..STAGES {
            if let Err(error) = run(stage) {
                if !process_exit {
                    return Err(error);
                }
                crate::log(&format!(
                    "ISOMR_PROCESS_EXIT_RESIDUE stage={stage} error={error}"
                ));
            }
            attempt.next = Some(stage + 1);
        }
        attempt.done = true;
        Ok(())
    }
}
struct InitAttempt<'a> {
    owner: &'a Lifecycle,
    ok: bool,
}
impl Drop for InitAttempt<'_> {
    fn drop(&mut self) {
        self.owner.lock().phase = if self.ok {
            Phase::Ready
        } else {
            Phase::FailedInit
        };
    }
}
struct LiveLease<'a>(&'a Lifecycle);
impl Drop for LiveLease<'_> {
    fn drop(&mut self) {
        self.0.lock().live -= 1;
    }
}
struct CloseAttempt<'a> {
    owner: &'a Lifecycle,
    next: Option<u32>,
    done: bool,
}
impl Drop for CloseAttempt<'_> {
    fn drop(&mut self) {
        self.owner.lock().phase = if self.done {
            Phase::Closed
        } else if let Some(next) = self.next {
            Phase::Closing {
                next,
                running: false,
            }
        } else {
            Phase::Ready
        };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn close_refusal_keeps_admission_and_partial_teardown_does_not() {
        let l = Lifecycle::default();
        assert!(l.live(|| Ok(())).is_err());
        l.initialize(|| Ok(())).unwrap();
        assert!(l
            .live(|| l.shutdown_with(false, || Ok(()), |_| Ok(())))
            .is_err());
        assert!(l
            .shutdown_with(false, || Err("ownership remains".into()), |_| panic!())
            .is_err());
        l.live(|| Ok(())).unwrap();
        let mut calls = vec![];
        assert!(l
            .shutdown_with(
                false,
                || Ok(()),
                |stage| {
                    calls.push(stage);
                    if stage == 3 {
                        Err("native stage failed".into())
                    } else {
                        Ok(())
                    }
                }
            )
            .is_err());
        assert_eq!(calls, [0, 1, 2, 3]);
        assert!(l.live(|| Ok(())).is_err());
        l.shutdown_with(
            false,
            || panic!("must not prepare twice"),
            |stage| {
                calls.push(stage);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(calls, [0, 1, 2, 3, 3, 4, 5, 6, 7, 8]);
        assert!(l.live(|| Ok(())).is_err());
        assert!(l.initialize(|| Ok(())).is_err());
        assert!(l.shutdown_with(false, || Ok(()), |_| Ok(())).is_err());
    }
    #[test]
    fn terminal_residue_does_not_reorder_teardown_and_init_failure_is_sticky() {
        let l = Lifecycle::default();
        assert!(l.initialize(|| Err("failed".into())).is_err());
        assert!(l.initialize(|| panic!("no second initialization")).is_err());
        let l = Lifecycle::default();
        l.initialize(|| Ok(())).unwrap();
        let mut stages = vec![];
        l.shutdown_with(
            true,
            || Ok(()),
            |stage| {
                stages.push(stage);
                if stage == 2 {
                    Err("native residue".into())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap();
        assert_eq!(stages, (0..STAGES).collect::<Vec<_>>());
    }
}
