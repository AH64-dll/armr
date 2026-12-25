//! Bounded ownership of one directly spawned worker. This is process lifecycle,
//! not a sandbox, a process-tree containment guarantee, or guest permissions.
#![forbid(unsafe_code)]
use std::{
    io,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);
impl Stop {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release);
    }
    fn requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reason {
    Exited,
    StopRequested,
    Deadline,
}
#[derive(Debug)]
pub struct Outcome {
    pub status: ExitStatus,
    pub reason: Reason,
}
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub timeout: Duration,
    pub poll: Duration,
}
impl Limits {
    fn validate(self) -> io::Result<Self> {
        if self.timeout.is_zero()
            || self.timeout > Duration::from_secs(3600)
            || self.poll.is_zero()
            || self.poll > Duration::from_millis(50)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid worker bounds",
            ));
        }
        Ok(self)
    }
}
pub struct Worker {
    child: Option<Child>,
    stop: Stop,
    limits: Limits,
    started: Instant,
}
impl Worker {
    /// Only caller-defined, trusted program/arguments. Never a guest-supplied shell command.
    pub fn start(mut command: Command, limits: Limits, stop: Stop) -> io::Result<Self> {
        let limits = limits.validate()?;
        if stop.requested() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "worker canceled before start",
            ));
        }
        let started = Instant::now();
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()?;
        Ok(Self {
            child: Some(child),
            stop,
            limits,
            started,
        })
    }
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }
    /// Poll only our Child handle, never an arbitrary process PID. Stop and
    /// timeout currently terminate this bounded helper; they do not constitute
    /// guest-cooperative cleanup. A successful exit after a request is not used
    /// as a positive execution result.
    pub fn finish(mut self) -> io::Result<Outcome> {
        let reason = loop {
            let status = self.child.as_mut().expect("owned live child").try_wait()?;
            // Linearize success at observation, after checking child status.
            // A request/deadline reached during try_wait now wins conservatively.
            let stop_requested = self.stop.requested();
            let timed_out = self.started.elapsed() >= self.limits.timeout;
            let reason = if stop_requested {
                Reason::StopRequested
            } else if timed_out {
                Reason::Deadline
            } else {
                Reason::Exited
            };
            if let Some(status) = status {
                self.child.take();
                return Ok(Outcome { status, reason });
            }
            if reason != Reason::Exited {
                break reason;
            }
            thread::sleep(
                self.limits
                    .poll
                    .min(self.limits.timeout.saturating_sub(self.started.elapsed())),
            );
        };
        let child = self.child.as_mut().expect("owned live child");
        // Race: child may exit between try_wait and kill. Re-check using same
        // handle, and propagate an actual termination failure rather than
        // pretending stopped.
        if let Err(error) = child.kill() {
            if let Some(status) = child.try_wait()? {
                self.child.take();
                return Ok(Outcome { status, reason });
            }
            return Err(error);
        }
        let status = child.wait()?;
        self.child.take();
        Ok(Outcome { status, reason })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            if child.try_wait().ok().flatten().is_none() {
                // Only reap after successful Stop, or an already exited
                // process. Never block Drop on an unkillable worker.
                if child.kill().is_ok() {
                    let _ = child.wait();
                } else {
                    let _ = child.try_wait();
                }
            }
        }
    }
}
