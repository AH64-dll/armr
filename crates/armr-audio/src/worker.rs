//! Wall-clock worker for A5 timed discard. Delivers at most one outstanding
//! completion to the guest-session dispatcher; no callback is run on the UI or
//! while holding the queue lock. Never opens an audio device or copies PCM.
use super::{AudioError, Completion, PcmFormat, PlayState, SilentSink};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerError {
    Audio(AudioError),
    Spawn,
    Stopped,
    Stale,
    Poisoned,
    Thread,
}
impl From<AudioError> for WorkerError {
    fn from(e: AudioError) -> Self {
        Self::Audio(e)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    owner: u64,
    pub completion: Completion,
    pub(crate) callback: Option<(u64, u64, u64)>,
    serial: u64,
}
struct State {
    hook: Option<(u64, u64, u64)>,
    sink: SilentSink,
    closed: bool,
    serial: u64,
    ready: Option<Receipt>,
    outstanding: Option<Receipt>,
    failure: Option<WorkerError>,
}
struct Shared {
    owner: u64,
    origin: Instant,
    state: Mutex<State>,
    changed: Condvar,
}
impl Shared {
    fn now(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
    fn lock(&self) -> Result<MutexGuard<'_, State>, WorkerError> {
        self.state.lock().map_err(|_| WorkerError::Poisoned)
    }
}
impl State {
    fn live(&self) -> Result<(), WorkerError> {
        if let Some(e) = self.failure {
            return Err(e);
        }
        if self.closed {
            Err(WorkerError::Stopped)
        } else {
            Ok(())
        }
    }
}
pub struct TimedWorker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}
impl TimedWorker {
    pub fn new(format: PcmFormat, capacity: u32) -> Result<Self, WorkerError> {
        let sink = SilentSink::new(format, capacity)?;
        static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
        let owner = NEXT_OWNER
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |p| p.checked_add(1))
            .map_err(|_| AudioError::Overflow)?;
        let shared = Arc::new(Shared {
            owner,
            origin: Instant::now(),
            state: Mutex::new(State {
                hook: None,
                sink,
                closed: false,
                serial: 0,
                ready: None,
                outstanding: None,
                failure: None,
            }),
            changed: Condvar::new(),
        });
        let w = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("armr-silent-audio".into())
            .spawn(move || {
                if let Err(e) = run(&w) {
                    let mut s = w.state.lock().unwrap_or_else(|p| p.into_inner());
                    s.failure = Some(e);
                    s.closed = true;
                    s.sink.close();
                    w.changed.notify_all();
                }
            })
            .map_err(|_| WorkerError::Spawn)?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }
    fn update<T>(
        &self,
        op: impl FnOnce(&mut State, u64) -> Result<T, WorkerError>,
    ) -> Result<T, WorkerError> {
        let mut s = self.shared.lock()?;
        s.live()?;
        let result = op(&mut s, self.shared.now())?;
        self.shared.changed.notify_all();
        Ok(result)
    }
    /// Only call after full readable guest-range validation, not endpoint checks.
    pub fn enqueue(&self, validated_bytes: u32) -> Result<(), WorkerError> {
        self.update(|s, n| Ok(s.sink.enqueue(validated_bytes, n)?))
    }
    pub(crate) fn register_hook(&self, hook: Option<(u64, u64, u64)>) -> Result<(), WorkerError> {
        self.update(|s, _| {
            s.hook = hook;
            Ok(())
        })
    }
    pub fn set_state(&self, state: PlayState) -> Result<(), WorkerError> {
        self.update(|s, n| Ok(s.sink.set_state(state, n)?))
    }
    pub fn clear(&self) -> Result<(), WorkerError> {
        self.update(|s, n| Ok(s.sink.clear(n)?))
    }
    pub fn snapshot(&self) -> Result<(PlayState, u32, (usize, u32)), WorkerError> {
        let s = self.shared.lock()?;
        s.live()?;
        Ok((
            s.sink.play_state(),
            s.sink.position_ms(),
            s.sink.queue_state(),
        ))
    }
    /// The guest session's designated dispatch thread waits/tries here. Never
    /// invoke guest instructions on the clock thread. A timeout is not a completion.
    pub fn take_ready(&self, timeout: Duration) -> Result<Option<Receipt>, WorkerError> {
        let s = self.shared.lock()?;
        s.live()?;
        let (mut s, _) = self
            .shared
            .changed
            .wait_timeout_while(s, timeout, |s| s.ready.is_none() && !s.closed)
            .map_err(|_| WorkerError::Poisoned)?;
        s.live()?;
        let next = s.ready.take();
        if next.is_some() {
            s.outstanding = next;
        }
        Ok(next)
    }
    /// Call on return from (or in place of) one guest completion callback. The
    /// original worker starts its following buffer wait only after that return.
    pub fn acknowledge(&self, r: Receipt) -> Result<(), WorkerError> {
        self.update(|s, n| {
            if s.outstanding != Some(r) {
                return Err(WorkerError::Stale);
            }
            s.sink.dispatch_complete(n)?;
            s.outstanding = None;
            Ok(())
        })
    }
    /// Interrupts any timed wait immediately; guest callbacks never run here
    /// so joining does not wait for user code. Never dispatch after shutdown.
    pub fn request_shutdown(&self) {
        {
            let mut s = self.shared.state.lock().unwrap_or_else(|p| p.into_inner());
            s.closed = true;
            s.sink.close();
            s.ready = None;
            s.outstanding = None;
            self.shared.changed.notify_all();
        }
    }
    pub fn shutdown(&mut self) -> Result<(), WorkerError> {
        self.request_shutdown();
        if let Some(t) = self.thread.take() {
            t.join().map_err(|_| WorkerError::Thread)?;
        }
        let s = self.shared.lock()?;
        if let Some(e) = s.failure {
            Err(e)
        } else {
            Ok(())
        }
    }
}
impl Drop for TimedWorker {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
fn run(shared: &Shared) -> Result<(), WorkerError> {
    let mut s = shared.lock()?;
    loop {
        if s.closed {
            return Ok(());
        }
        let now = shared.now();
        if let Some(completion) = s.sink.poll(now)? {
            s.serial = s.serial.checked_add(1).ok_or(AudioError::Overflow)?;
            s.ready = Some(Receipt {
                owner: shared.owner,
                callback: s.hook,
                completion,
                serial: s.serial,
            });
            shared.changed.notify_all();
        }
        s = if let Some(d) = s.sink.deadline_ns() {
            let dur = Duration::from_nanos(d.saturating_sub(shared.now()));
            shared
                .changed
                .wait_timeout(s, dur)
                .map_err(|_| WorkerError::Poisoned)?
                .0
        } else {
            shared.changed.wait(s).map_err(|_| WorkerError::Poisoned)?
        };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> TimedWorker {
        TimedWorker::new(
            PcmFormat::from_opensl(&[2, 1, 8_000_000, 16, 16, 0, 2]).unwrap(),
            2,
        )
        .unwrap()
    }
    #[test]
    fn one_player_cannot_ack_another_or_keep_a_wait_alive_on_stop() {
        let a = setup();
        let b = setup();
        for w in [&a, &b] {
            w.enqueue(2).unwrap();
            w.set_state(PlayState::Playing).unwrap();
        }
        let ra = a.take_ready(Duration::from_secs(3)).unwrap().unwrap();
        let rb = b.take_ready(Duration::from_secs(3)).unwrap().unwrap();
        assert_eq!(b.acknowledge(ra), Err(WorkerError::Stale));
        b.acknowledge(rb).unwrap();
        thread::scope(|scope| {
            let waiting = scope.spawn(|| b.take_ready(Duration::from_secs(60)));
            b.request_shutdown();
            assert_eq!(waiting.join().unwrap(), Err(WorkerError::Stopped));
        });
    }
    #[test]
    fn real_clock_negatives_exactly_once_and_shutdown() {
        let mut w = setup();
        w.enqueue(160).unwrap();
        w.enqueue(160).unwrap();
        assert_eq!(w.take_ready(Duration::ZERO), Ok(None));
        w.set_state(PlayState::Playing).unwrap();
        let a = w.take_ready(Duration::from_secs(3)).unwrap().unwrap();
        assert_eq!((a.completion.frames, a.completion.queue_index), (80, 1));
        assert_eq!(w.snapshot().unwrap().1, 10);
        assert_eq!(w.take_ready(Duration::ZERO), Ok(None));
        w.acknowledge(a).unwrap();
        assert_eq!(w.acknowledge(a), Err(WorkerError::Stale));
        let b = w.take_ready(Duration::from_secs(3)).unwrap().unwrap();
        assert_eq!(b.completion.queue_index, 2);
        w.acknowledge(b).unwrap();
        assert_eq!(w.snapshot().unwrap().1, 20);
        w.enqueue(160_000_000).unwrap();
        w.shutdown().unwrap();
        assert_eq!(w.take_ready(Duration::ZERO), Err(WorkerError::Stopped));
        assert_eq!(w.enqueue(100), Err(WorkerError::Stopped));
    }
}
