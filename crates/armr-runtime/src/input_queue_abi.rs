//! Live NativeActivity input, with identifier and guest-callback loopers.
//! The Activity creator pumps SDL; a registered guest worker may consume its
//! queue. Tokens and guest pipe/eventfd descriptor generations are never host handles.
//! Bounded motion snapshots are shared by desktop mouse and multi-contact input.
use super::guarded;
use crate::{
    call::{Call, Outcome},
    files::{Readiness, ReadinessWatch},
    Runtime,
};
use std::{
    collections::{BTreeMap, VecDeque},
    ffi::{c_char, c_int},
    sync::{
        atomic::{AtomicU64, Ordering},
        Condvar, Mutex,
    },
    time::{Duration, Instant},
};

const MAX_PENDING: usize = 256;
const MAX_IN_FLIGHT: usize = 128;
const MAX_KEYS: usize = 32;
const MAX_LOOPERS: usize = 128;
const MAX_OWNER_WAIT_MS: i32 = 250;
const WAIT_SLICE_MS: u64 = 4;
const MAX_FDS_PER_LOOPER: usize = 32;
const POLL_WAKE: i32 = -1;
const POLL_CALLBACK: i32 = -2;
const POLL_TIMEOUT: i32 = -3;
const POLL_ERROR: i32 = -4;
const AGAIN: i32 = -11;
const SOURCE_TOUCHSCREEN: u32 = 0x1002;
const SOURCE_KEYBOARD: u32 = 0x101;

fn token() -> Result<u64, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0x4951_0000_0000_0001);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| "native input handle namespace exhausted".into())
}
fn tid(runtime: &Runtime) -> Result<u32, String> {
    runtime
        .host
        .thread_id()
        .ok_or_else(|| "native input needs the actual guest thread identity".into())
}

#[path = "motion_contacts.rs"]
mod contacts;
#[path = "gamepad_input.rs"]
mod gamepad;
use contacts::{Contacts, Motion, Observation, Origin};
pub(crate) use gamepad::Report as GamepadReport;
#[derive(Clone, Copy)]
struct Key {
    action: i32,
    code: i32,
    down: i64,
    time: i64,
    repeat: u32,
    flags: i32,
}
enum Event {
    // Key-only queue slots stay small. Coalesced motion updates reuse the existing box.
    Motion(Box<Motion>),
    Key(Key),
    PadKey(Key),
    Stick(gamepad::Stick),
}
#[derive(Clone, Copy)]
struct Attach {
    owner: u32,
    looper: u64,
    callback: u64,
    generation: u64,
    enabled: bool,
    ident: i32,
    data: u64,
}
struct Queue {
    signal: Option<crate::files::InputSignal>,
    token: u64,
    creator: u32,
    attach: Option<Attach>,
    pending: VecDeque<Event>,
    issued: BTreeMap<u64, Event>,
    contacts: Contacts,
    pad: gamepad::Pad,
    keys_down: BTreeMap<i32, (i64, u32)>,
    last_time: i64,
}
impl Queue {
    fn consumer(&self) -> u32 {
        self.attach.map_or(self.creator, |a| a.owner)
    }
    fn detach(&mut self) {
        self.attach = None;
        // Old issued handles are no longer owned after a handoff. Pending
        // events and host capture/key state remain real, not fabricated anew.
        self.issued.clear();
    }
    fn new(owner: u32) -> Result<Self, String> {
        Ok(Self {
            token: token()?,
            creator: owner,
            signal: None,
            attach: None,
            pending: VecDeque::new(),
            issued: BTreeMap::new(),
            contacts: Contacts::default(),
            pad: gamepad::Pad::default(),
            keys_down: BTreeMap::new(),
            last_time: 0,
        })
    }
    fn enqueue(&mut self, event: Event) {
        if self.pending.is_empty() {
            if let Some(signal) = &self.signal {
                signal.set(true);
            }
        }
        self.pending.push_back(event);
    }
    fn check_time(&self, time: i64) -> Result<(), String> {
        if time < self.last_time {
            Err("native input clock regressed".into())
        } else {
            Ok(())
        }
    }
    // Reserve a release slot for every accepted pressed key/captured pointer,
    // so queued moves/repeats cannot starve terminal input transitions.
    fn room(&self, extra: usize) -> Result<(), String> {
        let used =
            self.pending.len() + self.keys_down.len() + self.contacts.len() + self.pad.reserved();
        if used + extra > MAX_PENDING {
            Err("native input queue is full (release slots reserved)".into())
        } else {
            Ok(())
        }
    }
    fn push_motion(&mut self, action: i32, x: f32, y: f32, time: i64) -> Result<(), String> {
        self.observe(
            action,
            Observation {
                source: Origin::Mouse,
                finger: 0,
                x,
                y,
                pressure: 0.0,
            },
            time,
        )
    }
    fn observe(&mut self, action: i32, contact: Observation, time: i64) -> Result<(), String> {
        self.check_time(time)?;
        // Commit state only once the bounded queue can accept the full transition.
        let mut after = self.contacts.clone();
        if let Some(event) = after.observe(action, contact, time)? {
            if action == 2 && matches!(self.pending.back(),Some(Event::Motion(m)) if m.action==2) {
                if let Some(Event::Motion(m)) = self.pending.back_mut() {
                    m.merge(event);
                }
            } else {
                if action == 0 {
                    self.room(2)?;
                } else if action == 2 {
                    self.room(1)?;
                }
                self.enqueue(Event::Motion(Box::new(event)));
            }
            self.contacts = after;
        }
        self.last_time = time;
        Ok(())
    }
    fn cancel_contacts(&mut self, time: i64) -> Result<(), String> {
        self.check_time(time)?;
        if let Some(e) = self.contacts.cancel(time) {
            self.enqueue(Event::Motion(Box::new(e)))
        }
        self.last_time = time;
        Ok(())
    }
    fn push_key(&mut self, action: i32, code: i32, time: i64) -> Result<(), String> {
        self.check_time(time)?;
        if !matches!(action, 0 | 1) || !(1..=288).contains(&code) {
            return Err("unsupported native key; only mapped Android down/up key codes".into());
        }
        let old = self.keys_down.get(&code).copied();
        let (down, repeat) = match (action, old) {
            (0, None) => {
                if self.keys_down.len() >= MAX_KEYS {
                    return Err("too many held native keys".into());
                }
                self.room(2)?;
                (time, 0)
            }
            (0, Some((down, repeat))) => {
                self.room(1)?;
                (
                    down,
                    repeat.checked_add(1).ok_or("native key repeat exhausted")?,
                )
            }
            (1, Some((down, _))) => (down, 0),
            _ => {
                self.last_time = time;
                return Ok(());
            }
        };
        if action == 0 {
            self.keys_down.insert(code, (down, repeat));
        } else {
            self.keys_down.remove(&code);
        }
        self.enqueue(Event::Key(Key {
            action,
            code,
            down,
            time,
            repeat,
            flags: 0,
        }));
        self.last_time = time;
        Ok(())
    }
    // Each accepted down reserved its eventual release slot in this queue.
    // An actual deactivation ends held keys without inventing fresh presses.
    fn cancel_held_keys(&mut self, time: i64) -> Result<(), String> {
        self.check_time(time)?;
        for (code, (down, _)) in std::mem::take(&mut self.keys_down) {
            self.enqueue(Event::Key(Key {
                action: 1,
                code,
                down,
                time,
                repeat: 0,
                flags: 0x20, // Android AKEY_EVENT_FLAG_CANCELED
            }));
        }
        self.last_time = time;
        Ok(())
    }
}
#[derive(Clone, Copy)]
struct FdAttach {
    watch: ReadinessWatch,
    callback: u64,
    generation: u64,
    interests: u32,
    ident: i32,
    data: u64,
}
#[derive(Clone, Copy)]
struct Frame {
    at: u64,
    pc: u64,
    data: u64,
}
fn frame_now() -> Result<u64, String> {
    use armr_platform::{Clock, ClockSource, SystemClocks};
    let t = SystemClocks
        .now(Clock::Monotonic)
        .map_err(|e| e.to_string())?;
    u64::try_from(t.seconds)
        .ok()
        .and_then(|s| s.checked_mul(1_000_000_000))
        .and_then(|s| s.checked_add(u64::from(t.nanoseconds)))
        .ok_or_else(|| "invalid monotonic choreographer clock".into())
}
/// Only final application shutdown, never a focus loss/pause/recreation. The
/// window owner captures the queue's actual worker looper *before* detach.
struct FinalDrain {
    armed: Instant,
    delivered_terminal_command: bool,
}
struct Looper {
    final_drain: Option<FinalDrain>,
    choreographer: Option<u64>,
    frames: VecDeque<Frame>,
    issued_frame: Option<Frame>,
    // Native-only record taken immediately after a successful poll dispatch.
    issued_fd: Option<[u64; 5]>,
    fds: BTreeMap<i32, FdAttach>,
    last_user_fd: Option<i32>,
    token: u64,
    allow_noncallback: bool,
    acquired: u32,
    wake: bool,
}
impl Looper {
    fn eligible_for_final_retirement(&self, now: Instant) -> bool {
        self.final_drain.as_ref().is_some_and(|s| {
            s.delivered_terminal_command
                && now.saturating_duration_since(s.armed) >= Duration::from_millis(350)
        }) && self.acquired == 0
            && self.choreographer.is_none()
            && self.frames.is_empty()
            && self.issued_frame.is_none()
            && self.issued_fd.is_none()
            && self.fds.len() == 1
            && self
                .fds
                .values()
                .all(|a| a.callback == 0 && a.ident == 1 && a.watch.is_pipe())
    }
}
#[derive(Default)]
struct State {
    closed: bool,
    activity_owner: Option<u32>,
    loopers: BTreeMap<u32, Looper>,
    queue: Option<Queue>,
}
impl State {
    fn prune_detached(&mut self, runtime: &Runtime, current: u32) {
        // Called with the input-state mutex held: another live guest cannot
        // prepare a looper between the actual thread snapshot and retain.
        // The thread table never enters the input module while locked.
        // If the host omitted the thread registry, absence is not evidence
        // of exit. Explicit references also outlive their original owner.
        let Some(threads) = runtime.host.threads() else {
            return;
        };
        let active = threads.active_ids();
        if let Some(q) = self.queue.as_mut() {
            if q.attach
                .is_some_and(|a| a.owner != current && !active.contains(&a.owner))
            {
                if !q.issued.is_empty() {
                    crate::log(&format!(
                        "ISOMR_INPUT_DISCARD issued={} reason=detached_worker_exit",
                        q.issued.len()
                    ));
                }
                q.detach();
            }
        }
        let queue_creator = self.queue.as_ref().map(|q| q.creator);
        let queue_consumer = self.queue.as_ref().map(Queue::consumer);
        self.loopers.retain(|owner, looper| {
            *owner == current
                || self.activity_owner == Some(*owner)
                || queue_creator == Some(*owner)
                || queue_consumer == Some(*owner)
                || looper.acquired != 0
                || active.contains(owner)
        });
    }
    fn prepare(&mut self, owner: u32, allow: bool) -> Result<u64, String> {
        if let Some(entry) = self.loopers.get_mut(&owner) {
            entry.allow_noncallback |= allow;
            return Ok(entry.token);
        }
        if self.loopers.len() >= MAX_LOOPERS {
            return Err("native looper bound exceeded".into());
        }
        let token = token()?;
        self.loopers.insert(
            owner,
            Looper {
                final_drain: None,
                choreographer: None,
                frames: VecDeque::new(),
                issued_frame: None,
                issued_fd: None,
                fds: BTreeMap::new(),
                last_user_fd: None,
                token,
                allow_noncallback: allow,
                acquired: 0,
                wake: false,
            },
        );
        Ok(token)
    }
    fn find_looper(&mut self, token: u64) -> Result<&mut Looper, String> {
        self.loopers
            .values_mut()
            .find(|entry| entry.token == token)
            .ok_or_else(|| "unknown or stale native looper".into())
    }
    fn queue_token(&mut self, token: u64) -> Result<&mut Queue, String> {
        self.queue
            .as_mut()
            .filter(|q| q.token == token)
            .ok_or_else(|| "unknown or stale native input queue".into())
    }
    fn queue(&mut self, owner: u32, token: u64) -> Result<&mut Queue, String> {
        let q = self.queue_token(token)?;
        if q.consumer() != owner {
            return Err("native input queue belongs to another consumer".into());
        }
        Ok(q)
    }
    fn remove_input_registration(&mut self, looper: u64, fd: i32) -> bool {
        let Some(q) = self.queue.as_mut() else {
            return false;
        };
        if q.signal.as_ref().is_none_or(|s| s.watch().fd() != fd) {
            return false;
        }
        let Some(a) = q
            .attach
            .as_mut()
            .filter(|a| a.looper == looper && a.enabled && a.callback != 0)
        else {
            return false;
        };
        a.enabled = false;
        true
    }
    fn creator_queue(&mut self, creator: u32, token: u64) -> Result<&mut Queue, String> {
        let q = self.queue_token(token)?;
        if q.creator != creator {
            return Err("native input must be fed by its Activity creator".into());
        }
        Ok(q)
    }
    fn issued(&self, owner: u32, token: u64) -> Result<&Event, String> {
        self.queue
            .as_ref()
            .filter(|q| q.consumer() == owner)
            .and_then(|q| q.issued.get(&token))
            .ok_or_else(|| "unknown, finished, or foreign-thread native input event".into())
    }
}
#[derive(Default)]
pub(crate) struct InputQueues {
    state: Mutex<State>,
    changed: Condvar,
}
impl InputQueues {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, State>, String> {
        let state = self
            .state
            .lock()
            .map_err(|_| "native input state poisoned")?;
        if state.closed {
            return Err("native input runtime already shut down".into());
        }
        Ok(state)
    }
    pub(crate) fn shutdown(&self) -> Result<(), String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "native input state poisoned")?;
        if let Some(q) = state.queue.take() {
            if !q.pending.is_empty() || !q.issued.is_empty() {
                crate::log(&format!(
                    "ISOMR_INPUT_DISCARD pending={} issued={} reason=runtime_shutdown",
                    q.pending.len(),
                    q.issued.len()
                ));
            }
        }
        state.activity_owner = None;
        state.loopers.clear();
        state.closed = true;
        self.changed.notify_all();
        Ok(())
    }
    fn poll(&self, c: &mut Call, owner: u32) -> Outcome {
        let timeout = c.x(0) as u32 as i32;
        let started = Instant::now();
        let deadline = if timeout >= 0 {
            Some(
                started
                    .checked_add(Duration::from_millis(timeout as u64))
                    .ok_or("native looper deadline overflow")?,
            )
        } else {
            None
        };
        // This borrowed real worker manager is stable for the runtime's life.
        // Check it outside the input mutex, so cancellation cannot invert the
        // worker-registry lock order. The terminal C ABI also wakes late waits.
        let workers = c.host.workers().ok();
        loop {
            if workers.is_some_and(|w| w.is_exiting()) {
                return poll_outputs(c, 0, 0, POLL_ERROR, 0);
            }
            let mut state = self
                .state
                .lock()
                .map_err(|_| "native input state poisoned")?;
            if state.closed {
                return poll_outputs(c, 0, 0, POLL_ERROR, 0);
            }
            let worker = state.activity_owner.is_some_and(|ui| ui != owner) && workers.is_some();
            let allowed_wait =
                (0..=MAX_OWNER_WAIT_MS).contains(&timeout) || (worker && timeout >= -1);
            let Some(looper) = state.loopers.get_mut(&owner) else {
                return poll_outputs(c, 0, 0, POLL_ERROR, 0);
            };
            let looper_token = looper.token;
            if looper.wake {
                // No event is associated with wake. Publish clean guest slots
                // before consuming it so an invalid output cannot lose a wake.
                poll_outputs(c, 0, 0, POLL_WAKE, 0)?;
                looper.wake = false;
                return Ok(());
            }
            // The official native_app_glue command pipe (ident 1) comes
            // first, then queued input, then other ready descriptors. A
            // continuous render-tick eventfd cannot starve touch/key delivery.
            // User descriptors are considered round-robin by numeric fd.
            let mut command = None;
            let mut user_first = None;
            let mut user_next = None;
            let mut stale = Vec::new();
            if !looper.fds.is_empty() {
                let fs = c
                    .host
                    .filesystem()
                    .ok_or("native looper has no guest file table")?;
                for (fd, a) in &looper.fds {
                    match fs.looper_ready(a.watch, a.interests) {
                        Ok(Readiness::Pending) => {}
                        Ok(Readiness::Stale) => stale.push(*fd),
                        Ok(Readiness::Ready(events)) => {
                            let signal = (a.watch.fd(), events, *a);
                            if a.callback == 0 && a.ident == 1 && a.watch.is_pipe() {
                                command = Some(signal);
                                break;
                            }
                            if user_first.is_none() {
                                user_first = Some(signal);
                            }
                            if looper.last_user_fd.is_none_or(|last| *fd > last)
                                && user_next.is_none()
                            {
                                user_next = Some(signal);
                            }
                        }
                        Err(errno) => {
                            c.trace =
                                Some(format!("native guest fd readiness failed: errno {errno}"));
                            return poll_outputs(c, 0, 0, POLL_ERROR, 0);
                        }
                    }
                }
            }
            for fd in stale {
                looper.fds.remove(&fd);
            }
            if let Some((fd, events, a)) = command {
                if let Some(drain) = looper.final_drain.as_mut() {
                    drain.delivered_terminal_command = true;
                }
                return poll_outputs(c, fd, events, a.ident, a.data);
            }
            let ready = state
                .queue
                .as_ref()
                .filter(|q| {
                    q.consumer() == owner && !q.pending.is_empty() && q.issued.len() < MAX_IN_FLIGHT
                })
                .and_then(|q| q.attach)
                .filter(|a| a.enabled && a.looper == looper_token && a.owner == owner);
            if let Some(a) = ready {
                if a.callback == 0 {
                    // Preserve the original identifier-only contract.
                    return poll_outputs(c, -1, 1, a.ident, a.data);
                }
                let watch = state
                    .queue
                    .as_ref()
                    .and_then(|q| q.signal.as_ref())
                    .ok_or("input callback has no notification fd")?
                    .watch();
                let fs = c
                    .host
                    .filesystem()
                    .ok_or("input callback has no guest file table")?;
                if matches!(fs.looper_ready(watch,1),Ok(Readiness::Ready(bits)) if bits&1!=0) {
                    let looper = state
                        .loopers
                        .get_mut(&owner)
                        .ok_or("input looper retired")?;
                    if looper.issued_fd.is_some() {
                        return Err("undelivered native input callback".into());
                    }
                    poll_outputs(c, 0, 0, POLL_CALLBACK, 0)?;
                    looper.issued_fd =
                        Some([a.callback, watch.fd() as u64, 1, a.data, a.generation]);
                    return Ok(());
                }
            }
            // Command/input queues retain priority. Deliver due work on the
            // caller's own guest thread only; the native CPU finishes this
            // poll after the Android callback really returns.
            if let Some(l) = state
                .loopers
                .get_mut(&owner)
                .filter(|l| !l.frames.is_empty())
            {
                let now = frame_now()?;
                if let Some(index) = l.frames.iter().position(|f| f.at <= now) {
                    if l.issued_frame.is_some() {
                        return Err("undelivered frame callback".into());
                    }
                    poll_outputs(c, 0, 0, -2, 0)?;
                    l.issued_frame = l.frames.remove(index);
                    return Ok(());
                }
            }
            if let Some((fd, events, a)) = user_next.or(user_first) {
                let looper = state
                    .loopers
                    .get_mut(&owner)
                    .ok_or("native looper retired")?;
                if a.callback != 0 {
                    if looper.issued_fd.is_some() {
                        return Err("undelivered native fd callback".into());
                    }
                    poll_outputs(c, 0, 0, POLL_CALLBACK, 0)?;
                    looper.issued_fd =
                        Some([a.callback, fd as u64, events as u64, a.data, a.generation]);
                } else {
                    poll_outputs(c, fd, events, a.ident, a.data)?;
                }
                looper.last_user_fd = Some(fd);
                return Ok(());
            }
            // Final shutdown can leave a worker asking for an infinite wait
            // *again*, after it has consumed the last native-glue command and
            // lost its input queue/window. Never invent an event or timeout.
            // Only retire the actual unshared looper when nothing is ready;
            // the existing "no looper" rule then returns POLL_ERROR. A guest
            // that doesn't genuinely unwind is still failed at its deadline.
            if timeout == -1
                && state.queue.is_none()
                && state
                    .loopers
                    .get(&owner)
                    .is_some_and(|l| l.eligible_for_final_retirement(Instant::now()))
            {
                poll_outputs(c, 0, 0, POLL_ERROR, 0)?;
                state.loopers.remove(&owner);
                drop(state);
                crate::log("ARMR_NATIVE_LOOPER final-worker-retired after terminal command and indefinite idle poll");
                return Ok(());
            }
            if !allowed_wait {
                c.trace = Some("native looper indefinite/over-250ms owner wait unsupported".into());
                return poll_outputs(c, 0, 0, POLL_ERROR, 0);
            }
            let slice = Duration::from_millis(WAIT_SLICE_MS);
            let remaining = deadline.map_or(slice, |d| {
                d.saturating_duration_since(Instant::now()).min(slice)
            });
            if remaining.is_zero() {
                return poll_outputs(c, 0, 0, POLL_TIMEOUT, 0);
            }
            // Input/wake/terminal state notify directly. A real OS pipe write
            // does not have an input-side condition variable, so recheck its
            // zero-time readiness each bounded slice. A worker's requested
            // deadline is real (no fake timeout return per slice).
            let (guard, _) = self
                .changed
                .wait_timeout(state, remaining)
                .map_err(|_| "native looper wait poisoned")?;
            drop(guard);
        }
    }
}

fn poll_outputs(c: &mut Call, fd: i32, events: i32, ident: i32, data: u64) -> Outcome {
    let outs = [(c.x(1), 4), (c.x(2), 4), (c.x(3), 8)];
    for (i, &(address, len)) in outs.iter().enumerate() {
        if address == 0 {
            continue;
        }
        let end = address
            .checked_add(len)
            .ok_or("native poll output overflow")?;
        if !c.host.writable(address, len as usize)
            || outs[..i].iter().any(|&(earlier, size)| {
                earlier != 0
                    && earlier
                        .checked_add(size)
                        .is_none_or(|last| address < last && earlier < end)
            })
        {
            return Err("invalid or overlapping native poll output".into());
        }
    }
    if (c.x(1) != 0 && !c.host.write_u32(c.x(1), fd as u32))
        || (c.x(2) != 0 && !c.host.write_u32(c.x(2), events as u32))
        || (c.x(3) != 0 && !c.host.write_u64(c.x(3), data))
    {
        return Err("native poll output write failed".into());
    }
    c.ret_int(ident)
}

/// Android NativeActivity's owner has an actual thread-associated looper
/// before onCreate, even if it never registers input queue callbacks. Only
/// the explicit guest prepare flag enables identifier-based attachments.
pub(crate) fn prepare_activity_looper(runtime: &Runtime) -> Result<(), String> {
    let owner = tid(runtime)?;
    let mut state = runtime.input_queues.lock()?;
    if state.activity_owner.is_some_and(|ui| ui != owner) {
        return Err("NativeActivity owner thread changed".into());
    }
    state.activity_owner = Some(owner);
    state.prune_detached(runtime, owner);
    state.prepare(owner, false)?;
    Ok(())
}
pub(crate) fn create_queue(runtime: &Runtime) -> Result<u64, String> {
    let owner = tid(runtime)?;
    let mut state = runtime.input_queues.lock()?;
    if state.queue.is_some() {
        return Err("native activity already owns an input queue".into());
    }
    if state.activity_owner.is_some_and(|ui| ui != owner) {
        return Err("only the Activity creator can create its input queue".into());
    }
    state.activity_owner = Some(owner);
    // Android's owner thread already has a looper. Prepare(ALLOW_NON_CALLBACKS)
    // remains explicit before an app attaches an identifier-only queue.
    state.prune_detached(runtime, owner);
    state.prepare(owner, false)?;
    let queue = Queue::new(owner)?;
    let handle = queue.token;
    state.queue = Some(queue);
    Ok(handle)
}
/// Snapshot a capability for the guest worker that *actually* consumed the
/// live Activity's input. Never infer this from a thread ID or from any open fd.
pub(crate) fn final_consumer(runtime: &Runtime, queue: u64) -> Result<Option<(u32, u64)>, String> {
    let owner = tid(runtime)?;
    let state = runtime.input_queues.lock()?;
    let Some(q) = state
        .queue
        .as_ref()
        .filter(|q| q.token == queue && q.creator == owner)
    else {
        return Err("unknown Activity input queue during shutdown".into());
    };
    Ok(q.attach
        .filter(|a| a.owner != owner)
        .map(|a| (a.owner, a.looper)))
}
pub(crate) fn arm_final_consumer(runtime: &Runtime, consumer: Option<(u32, u64)>) -> Outcome {
    let Some((owner, token)) = consumer else {
        return Ok(());
    };
    let mut state = runtime.input_queues.lock()?;
    if state.queue.is_none() {
        if let Some(looper) = state.loopers.get_mut(&owner).filter(|l| l.token == token) {
            looper.final_drain = Some(FinalDrain {
                armed: Instant::now(),
                delivered_terminal_command: false,
            });
        }
    }
    drop(state);
    runtime.input_queues.changed.notify_all();
    Ok(())
}

pub(crate) fn destroy_queue(runtime: &Runtime, queue: u64) {
    if let (Ok(owner), Ok(mut state)) = (tid(runtime), runtime.input_queues.lock()) {
        if state
            .queue
            .as_ref()
            .is_some_and(|q| q.creator == owner && q.token == queue)
        {
            if let Some(q) = state.queue.take() {
                if !q.pending.is_empty() || !q.issued.is_empty() {
                    crate::log(&format!(
                        "ISOMR_INPUT_DISCARD pending={} issued={} reason=queue_destroy",
                        q.pending.len(),
                        q.issued.len()
                    ));
                }
            }
            runtime.input_queues.changed.notify_all();
        }
    }
}
/// The Activity creator can observe how many accepted events the worker has
/// not finished before teardown. This is a real count, never a fake receipt.
pub(crate) fn outstanding(runtime: &Runtime, queue: u64) -> Result<usize, String> {
    let owner = tid(runtime)?;
    let mut state = runtime.input_queues.lock()?;
    let q = state.creator_queue(owner, queue)?;
    Ok(q.pending.len() + q.issued.len())
}

pub(crate) fn push_motion(
    runtime: &Runtime,
    queue: u64,
    action: i32,
    x: f32,
    y: f32,
    time_ns: i64,
) -> Result<(), String> {
    runtime
        .input_queues
        .lock()?
        .creator_queue(tid(runtime)?, queue)?
        .push_motion(action, x, y, time_ns)?;
    runtime.input_queues.changed.notify_all();
    Ok(())
}
pub(crate) struct TouchSample {
    pub device: i64,
    pub finger: i64,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}

pub(crate) fn touch(
    runtime: &Runtime,
    queue: u64,
    action: i32,
    sample: TouchSample,
    time: i64,
) -> Result<(), String> {
    let TouchSample {
        device,
        finger,
        x,
        y,
        pressure,
    } = sample;
    let mut state = runtime.input_queues.lock()?;
    let q = state.creator_queue(tid(runtime)?, queue)?;
    if action == 4 && !q.contacts.contains(Origin::Touch(device), finger) {
        q.check_time(time)?;
        q.last_time = time;
        return Ok(());
    }
    if action == 3 || action == 4 {
        q.cancel_contacts(time)?
    } else {
        q.observe(
            action,
            Observation {
                source: Origin::Touch(device),
                finger,
                x,
                y,
                pressure,
            },
            time,
        )?;
    }
    drop(state);
    runtime.input_queues.changed.notify_all();
    Ok(())
}
pub(crate) fn gamepad_sample(
    r: &Runtime,
    queue: u64,
    s: GamepadReport,
    time: i64,
) -> Result<(), String> {
    let mut state = r.input_queues.lock()?;
    let q = state.creator_queue(tid(r)?, queue)?;
    let changed = q.pad_sample(s, time)?;
    drop(state);
    if changed {
        r.input_queues.changed.notify_all()
    }
    Ok(())
}
pub(crate) fn push_key(
    runtime: &Runtime,
    queue: u64,
    action: i32,
    keycode: i32,
    time_ns: i64,
) -> Result<(), String> {
    runtime
        .input_queues
        .lock()?
        .creator_queue(tid(runtime)?, queue)?
        .push_key(action, keycode, time_ns)?;
    runtime.input_queues.changed.notify_all();
    Ok(())
}

pub(crate) fn cancel_held_keys(runtime: &Runtime, queue: u64, time_ns: i64) -> Result<(), String> {
    runtime
        .input_queues
        .lock()?
        .creator_queue(tid(runtime)?, queue)?
        .cancel_held_keys(time_ns)?;
    runtime.input_queues.changed.notify_all();
    Ok(())
}
/// Only the native import adapter immediately following an actual poll
/// callback may take this record; the three words are not guest pointers to host memory.
/// SAFETY: caller provides a live runtime and three writable host words.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_take_choreographer_frame(
    runtime: *const Runtime,
    out: *mut u64,
) -> i32 {
    if runtime.is_null() || out.is_null() {
        return 0;
    }
    let runtime = unsafe { &*runtime };
    let Ok(owner) = tid(runtime) else { return 0 };
    let Ok(mut state) = runtime.input_queues.lock() else {
        return 0;
    };
    let Some(frame) = state
        .loopers
        .get_mut(&owner)
        .and_then(|l| l.issued_frame.take())
    else {
        return 0;
    };
    unsafe {
        std::ptr::copy_nonoverlapping([frame.pc, frame.at, frame.data].as_ptr(), out, 3);
    }
    1
}

/// Transfers a single dispatch record to its own CPU only. fd/event masks and
/// the lifetime token are host-validated metadata, never guest-writable slots.
/// SAFETY: the native caller owns five writable words and a live runtime.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_take_looper_fd_callback(
    runtime: *const Runtime,
    out: *mut u64,
) -> i32 {
    if runtime.is_null() || out.is_null() {
        return 0;
    }
    let runtime = unsafe { &*runtime };
    let Ok(owner) = tid(runtime) else { return 0 };
    let Ok(mut state) = runtime.input_queues.lock() else {
        return 0;
    };
    let Some(words) = state
        .loopers
        .get_mut(&owner)
        .and_then(|l| l.issued_fd.take())
    else {
        return 0;
    };
    unsafe {
        std::ptr::copy_nonoverlapping(words.as_ptr(), out, 5);
    }
    1
}

/// Complete only the host-held registration generation that really invoked the
/// current callback. Returning zero must never cancel a replacement registered
/// from within this callback, a nested poll, or a reused numeric fd.
/// SAFETY: runtime is the live native polling frame's retained runtime.
#[no_mangle]
pub unsafe extern "C" fn armr_rt_finish_looper_fd_callback(
    runtime: *const Runtime,
    fd: i32,
    generation: u64,
    keep: i32,
) -> i32 {
    if runtime.is_null() {
        return 0;
    }
    let runtime = unsafe { &*runtime };
    let Ok(owner) = tid(runtime) else { return 0 };
    let Ok(mut state) = runtime.input_queues.lock() else {
        return 0;
    };
    if keep == 0 {
        if let Some(q) = state.queue.as_mut() {
            if q.signal.as_ref().is_some_and(|s| s.watch().fd() == fd) {
                if let Some(a) = q
                    .attach
                    .as_mut()
                    .filter(|a| a.owner == owner && a.generation == generation)
                {
                    a.enabled = false;
                }
            }
        }
    }
    if let Some(l) = state.loopers.get_mut(&owner) {
        if keep == 0 && l.fds.get(&fd).is_some_and(|a| a.generation == generation) {
            l.fds.remove(&fd);
        }
    }
    1
}

pub(crate) fn dispatch(c: &mut Call, name: &str) -> Outcome {
    let owner = tid(c.runtime)?;
    let input = &c.runtime.input_queues;
    if name == "ALooper_pollOnce" {
        return input.poll(c, owner);
    }
    let mut state = input.lock()?;
    match name {
        "AChoreographer_getInstance" => {
            let Some(l) = state.loopers.get_mut(&owner) else {
                return c.ret(0);
            };
            let handle = if let Some(t) = l.choreographer {
                t
            } else {
                let t = token()?;
                l.choreographer = Some(t);
                t
            };
            c.ret(handle)
        }
        "AChoreographer_postFrameCallback"
        | "AChoreographer_postFrameCallback64"
        | "AChoreographer_postFrameCallbackDelayed"
        | "AChoreographer_postFrameCallbackDelayed64" => {
            let l = state
                .loopers
                .values_mut()
                .find(|l| l.choreographer == Some(c.x(0)))
                .ok_or("invalid or retired native choreographer")?;
            let pc = c.x(1);
            if pc == 0 || pc & 3 != 0 || l.frames.len() >= 64 {
                return Err("invalid or full choreographer callback queue".into());
            }
            // Android LP64 uses long/int64 nanoseconds; delayed API uses a
            // long delay in milliseconds. Our software display clock has a
            // fixed 60 Hz cadence, not a physical display vsync claim.
            let delay = if name.contains("Delayed") {
                (c.x(3) as i64).max(0) as u64
            } else {
                0
            };
            let period = 16_666_667u64;
            let base = frame_now()?
                .checked_add(
                    delay
                        .checked_mul(1_000_000)
                        .ok_or("oversized frame callback delay")?,
                )
                .ok_or("oversized frame callback deadline")?;
            let at = (base / period + 1)
                .checked_mul(period)
                .ok_or("oversized frame callback deadline")?;
            l.frames.push_back(Frame {
                at,
                pc,
                data: c.x(2),
            });
            input.changed.notify_all();
            Ok(())
        }
        "ALooper_prepare" => {
            let flags = c.x(0) as u32;
            if flags & !1 != 0 {
                return Err("unsupported native looper prepare flags".into());
            }
            state.prune_detached(c.runtime, owner);
            c.ret(state.prepare(owner, flags & 1 != 0)?)
        }
        "ALooper_forThread" => c.ret(state.loopers.get(&owner).map_or(0, |l| l.token)),
        "ALooper_acquire" | "ALooper_release" | "ALooper_wake" => {
            let l = state.find_looper(c.x(0))?;
            match name {
                "ALooper_acquire" => {
                    l.acquired = l
                        .acquired
                        .checked_add(1)
                        .ok_or("native looper acquire overflow")?
                }
                "ALooper_release" => {
                    l.acquired = l
                        .acquired
                        .checked_sub(1)
                        .ok_or("native looper release without acquire")?
                }
                _ => {
                    l.wake = true;
                    input.changed.notify_all();
                }
            }
            if name == "ALooper_release" {
                state.prune_detached(c.runtime, owner);
            }
            Ok(())
        }
        "ALooper_addFd" => {
            let fd = c.x(1) as u32 as i32;
            let ident = c.x(2) as u32 as i32;
            // Registration belongs to the supplied looper, not the caller.
            // Polling and dispatch still use the polling thread's own table.
            state.prune_detached(c.runtime, owner);
            let Ok(l) = state.find_looper(c.x(0)) else {
                return c.ret_int(-1);
            };
            let interests = c.x(3) as u32;
            let callback = c.x(4);
            if fd < 0
                || interests & !3 != 0
                || interests == 0
                || callback & 3 != 0
                || (callback == 0 && (!l.allow_noncallback || ident < 0))
            {
                return c.ret_int(-1);
            }
            if !l.fds.contains_key(&fd) && l.fds.len() >= MAX_FDS_PER_LOOPER {
                return c.ret_int(-1);
            }
            let Some(fs) = c.host.filesystem() else {
                return c.ret_int(-1);
            };
            let watch = match fs.watch_looper(fd) {
                Ok(watch) => watch,
                Err(errno) => {
                    c.trace = Some(format!("native looper refused guest FD: errno {errno}"));
                    return c.ret_int(-1);
                }
            };
            l.fds.insert(
                fd,
                FdAttach {
                    watch,
                    callback,
                    generation: token()?,
                    interests,
                    ident,
                    data: c.x(5),
                },
            );
            state.remove_input_registration(c.x(0), fd); // successful explicit re-registration replaces the queue callback
            input.changed.notify_all();
            c.ret_int(1)
        }
        "ALooper_removeFd" => {
            state.prune_detached(c.runtime, owner);
            let Ok(l) = state.find_looper(c.x(0)) else {
                return c.ret_int(-1);
            };
            let fd = c.x(1) as u32 as i32;
            let removed = l.fds.remove(&fd).is_some();
            let removed = state.remove_input_registration(c.x(0), fd) || removed;
            input.changed.notify_all();
            c.ret_int(i32::from(removed))
        }
        "AInputQueue_attachLooper" => {
            let looper = state
                .loopers
                .get(&owner)
                .filter(|l| l.token == c.x(1))
                .ok_or("native input requires the actual consumer looper")?;
            let callback = c.x(3);
            let ident = c.x(2) as u32 as i32;
            if callback & 3 != 0 || (callback == 0 && (ident < 0 || !looper.allow_noncallback)) {
                return Err("invalid input callback or identifier-only looper registration".into());
            }
            let attach = Attach {
                owner,
                looper: looper.token,
                ident,
                data: c.x(4),
                callback,
                generation: token()?,
                enabled: true,
            };
            let ui = state.activity_owner;
            let q = state.queue_token(c.x(0))?;
            // The Activity creator may attach directly, or pass its opaque
            // queue token to an actual guest worker. Never steal a currently
            // attached queue from a different live consumer.
            if q.creator != owner && (ui != Some(q.creator) || c.host.workers().is_err()) {
                return Err("native input consumer is not an Activity worker".into());
            }
            if q.attach.is_some_and(|old| old.owner != owner) || !q.issued.is_empty() {
                return Err(
                    "detach the previous native consumer and finish issued events first".into(),
                );
            }
            let watch = if callback != 0 {
                let fs = c
                    .host
                    .filesystem()
                    .ok_or("input callbacks require guest descriptors")?;
                if q.signal
                    .as_ref()
                    .is_none_or(|s| matches!(fs.looper_ready(s.watch(), 1), Ok(Readiness::Stale)))
                {
                    let notify = fs
                        .new_input_signal()
                        .map_err(|e| format!("input notification fd unavailable: {e}"))?;
                    notify.set(!q.pending.is_empty());
                    q.signal = Some(notify);
                }
                q.signal.as_ref().map(|s| s.watch())
            } else {
                None
            };
            q.attach = Some(attach);
            if let Some(watch) = watch {
                state.find_looper(attach.looper)?.fds.remove(&watch.fd());
            }
            input.changed.notify_all();
            Ok(())
        }
        "AInputQueue_detachLooper" => {
            let q = state.queue(owner, c.x(0))?;
            if !q.issued.is_empty() {
                return Err("native input consumer must finish issued events before detach".into());
            }
            q.detach();
            input.changed.notify_all();
            Ok(())
        }
        "AInputQueue_hasEvents" => {
            c.ret_int(i32::from(!state.queue(owner, c.x(0))?.pending.is_empty()))
        }
        "AInputQueue_getEvent" => {
            let q = state.queue(owner, c.x(0))?;
            if q.pending.is_empty() || q.issued.len() >= MAX_IN_FLIGHT {
                return c.ret_int(AGAIN);
            }
            let out = c.x(1);
            if out == 0 || !c.host.writable(out, 8) {
                return Err("invalid native input event output".into());
            }
            let handle = token()?;
            if !c.host.write_u64(out, handle) {
                return Err("native input event output write failed".into());
            }
            let event = q.pending.pop_front().unwrap();
            if q.pending.is_empty() {
                if let Some(s) = &q.signal {
                    s.set(false);
                }
            }
            q.issued.insert(handle, event);
            c.ret_int(0)
        }
        "AInputQueue_preDispatchEvent" => {
            if !state.queue(owner, c.x(0))?.issued.contains_key(&c.x(1)) {
                return Err("native input predispatch of unknown event".into());
            }
            // No Android IME/system predispatch: retain actual event for app.
            c.ret_int(0)
        }
        "AInputQueue_finishEvent" => {
            // Retire exactly the issued event. Unhandled events cannot be
            // forwarded to an Android system/IME, which is not present here.
            if state.queue(owner, c.x(0))?.issued.remove(&c.x(1)).is_none() {
                return Err("native input event already finished or unknown".into());
            }
            input.changed.notify_all();
            Ok(())
        }
        _ => {
            let event = state.issued(owner, c.x(0))?;
            match name {
                "AInputEvent_getType" => {
                    c.ret_int(if matches!(event, Event::Motion(_) | Event::Stick(_)) {
                        2
                    } else {
                        1
                    })
                }
                "AInputEvent_getSource" => c.ret(u64::from(gamepad::source(event))),
                // A positive app-local controller identity, not a platform hardware identifier.
                "AInputEvent_getDeviceId" => {
                    c.ret_int(if matches!(event, Event::PadKey(_) | Event::Stick(_)) {
                        1
                    } else {
                        -1
                    })
                }
                _ => match event {
                    Event::Motion(m) => match name {
                        "AMotionEvent_getAction" => c.ret_int(m.action),
                        "AMotionEvent_getPointerCount" => c.ret(m.frame.points.len() as u64),
                        "AMotionEvent_getEventTime" => c.ret(m.frame.time as u64),
                        "AMotionEvent_getDownTime" => c.ret(m.down as u64),
                        "AMotionEvent_getHistorySize" => c.ret(m.history.len() as u64),
                        "AMotionEvent_getPointerId" => c.ret_int(m.frame.point(c.x(1))?.id),
                        "AMotionEvent_getToolType" => {
                            m.frame.point(c.x(1))?;
                            c.ret_int(1)
                        }
                        "AMotionEvent_getX" | "AMotionEvent_getRawX" => {
                            c.ret_s(m.frame.point(c.x(1))?.x)
                        }
                        "AMotionEvent_getY" | "AMotionEvent_getRawY" => {
                            c.ret_s(m.frame.point(c.x(1))?.y)
                        }
                        "AMotionEvent_getPressure" => c.ret_s(m.frame.point(c.x(1))?.pressure),
                        "AMotionEvent_getAxisValue" => {
                            c.ret_s(m.frame.point(c.x(2))?.axis(c.x(1) as i32))
                        }
                        "AMotionEvent_getHistoricalEventTime"
                        | "AMotionEvent_getHistoricalX"
                        | "AMotionEvent_getHistoricalY"
                        | "AMotionEvent_getHistoricalRawX"
                        | "AMotionEvent_getHistoricalRawY"
                        | "AMotionEvent_getHistoricalPressure"
                        | "AMotionEvent_getHistoricalAxisValue" => {
                            let hi = match name {
                                "AMotionEvent_getHistoricalEventTime" => 1,
                                "AMotionEvent_getHistoricalAxisValue" => 3,
                                _ => 2,
                            };
                            let frame = m
                                .history
                                .get(
                                    usize::try_from(c.x(hi))
                                        .map_err(|_| "invalid Android history index")?,
                                )
                                .ok_or("invalid Android history index")?;
                            match name {
                                "AMotionEvent_getHistoricalEventTime" => c.ret(frame.time as u64),
                                "AMotionEvent_getHistoricalAxisValue" => {
                                    c.ret_s(frame.point(c.x(2))?.axis(c.x(1) as i32))
                                }
                                "AMotionEvent_getHistoricalX"
                                | "AMotionEvent_getHistoricalRawX" => {
                                    c.ret_s(frame.point(c.x(1))?.x)
                                }
                                "AMotionEvent_getHistoricalY"
                                | "AMotionEvent_getHistoricalRawY" => {
                                    c.ret_s(frame.point(c.x(1))?.y)
                                }
                                _ => c.ret_s(frame.point(c.x(1))?.pressure),
                            }
                        }
                        _ => Err("wrong or unsupported Android motion query".into()),
                    },
                    Event::Stick(s) => s.query(c, name),
                    Event::PadKey(k) | Event::Key(k) => match name {
                        "AKeyEvent_getAction" => c.ret_int(k.action),
                        "AKeyEvent_getKeyCode" => c.ret_int(k.code),
                        "AKeyEvent_getRepeatCount" => c.ret(u64::from(k.repeat)),
                        "AKeyEvent_getDownTime" => c.ret(k.down as u64),
                        "AKeyEvent_getEventTime" => c.ret(k.time as u64),
                        "AKeyEvent_getFlags" => c.ret_int(k.flags),
                        // No fabricated hardware scan codes or modifier state.
                        "AKeyEvent_getMetaState" | "AKeyEvent_getScanCode" => c.ret_int(0),
                        _ => Err("wrong or unsupported key event getter".into()),
                    },
                },
            }
        }
    }
}

// Native host API: these functions provide the same checked owner-bound
// operations as the live Activity adapter. The caller owns the Runtime.
#[no_mangle]
unsafe extern "C" fn armr_input_queue_create_v1(
    runtime: *const Runtime,
    out: *mut u64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let r = runtime.as_ref().ok_or("missing native input runtime")?;
            let out = out.as_mut().ok_or("missing native input queue result")?;
            *out = create_queue(r)?;
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_input_queue_destroy_v1(runtime: *const Runtime, queue: u64) {
    if let Some(r) = unsafe { runtime.as_ref() } {
        destroy_queue(r, queue);
    }
}
#[no_mangle]
unsafe extern "C" fn armr_input_queue_motion_v1(
    runtime: *const Runtime,
    queue: u64,
    action: i32,
    x: f32,
    y: f32,
    time_ns: i64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            push_motion(
                runtime.as_ref().ok_or("missing native input runtime")?,
                queue,
                action,
                x,
                y,
                time_ns,
            )
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_input_queue_key_v1(
    runtime: *const Runtime,
    queue: u64,
    action: i32,
    keycode: i32,
    time_ns: i64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            push_key(
                runtime.as_ref().ok_or("missing native input runtime")?,
                queue,
                action,
                keycode,
                time_ns,
            )
        })
    }
}

/// Terminal cancellation before host joins any worker. No late guest poll can
/// park; all pending and issued capabilities become invalid. The runtime is
/// not reusable after this process-level failure.
#[no_mangle]
unsafe extern "C" fn armr_input_queue_cancel_v1(runtime: *const Runtime) {
    if let Some(r) = unsafe { runtime.as_ref() } {
        let _ = r.input_queues.shutdown();
    }
}

#[cfg(all(test, unix))]
mod final_drain_tests {
    use super::*;
    use crate::testing::Guest;
    #[test]
    fn terminal_retirement_requires_a_consumed_unique_pipe_and_no_other_owner() {
        let g = Guest::new();
        assert_eq!(g.call("pipe", &[g.data]), 0);
        let raw = g.bytes(g.data, 8);
        let read = u32::from_le_bytes(raw[..4].try_into().unwrap()) as u64;
        let write = u32::from_le_bytes(raw[4..].try_into().unwrap()) as u64;
        let token = g.call("ALooper_prepare", &[1]);
        let id = tid(&g.runtime).unwrap();
        assert_eq!(g.call("ALooper_addFd", &[token, read, 1, 1, 0, 42]), 1);
        let check = |at: Instant| {
            g.runtime.input_queues.lock().unwrap().loopers[&id].eligible_for_final_retirement(at)
        };
        let later = Instant::now() + Duration::from_secs(2);
        assert!(!check(later)); // nonterminal (normal activity / recreation)
        arm_final_consumer(&g.runtime, Some((id, token + 1))).unwrap();
        assert!(!check(later)); // even the same TID is not the same looper
        arm_final_consumer(&g.runtime, Some((id, token))).unwrap();
        assert!(!check(later)); // no command issued yet
        g.write(g.data + 16, b"Q");
        assert_eq!(g.call("write", &[write, g.data + 16, 1]), 1);
        assert_eq!(g.call("ALooper_pollOnce", &[0, 0, 0, 0]), 1); // actual command pipe readiness
        assert_eq!(g.call("read", &[read, g.data + 32, 1]), 1);
        assert!(!check(Instant::now())); // cooperative cleanup grace
        assert!(check(later));
        g.call("ALooper_acquire", &[token]);
        assert!(!check(later));
        g.call("ALooper_release", &[token]);
        assert!(check(later));
        assert_eq!(g.call("pipe", &[g.data]), 0);
        let extra = u32::from_le_bytes(g.bytes(g.data, 4).try_into().unwrap()) as u64;
        assert_eq!(g.call("ALooper_addFd", &[token, extra, 72, 1, 0, 0]), 1);
        assert!(!check(later)); // independent work still registered
        assert_eq!(g.call("ALooper_removeFd", &[token, extra]), 1);
        assert!(check(later));
        assert_ne!(g.call("AChoreographer_getInstance", &[]), 0);
        assert!(!check(later)); // a display-timing client must never be retired by this policy
    }
}
