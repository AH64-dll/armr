//! Bounded NDK motion/key event queue for one NativeActivity owner thread.
//!
//! Host window events enter `window_mut()`. The runtime pumps a ready callback
//! *outside* the window procedure, enters the guest PC on its normal executor,
//! and supplies the result to `complete_callback`. No guest pointer is a host
//! pointer. This slice is single-touch; it does not fabricate text/IME,
//! physical sensors, native fd reads or Android system predispatch events.
use crate::{KeyAction, PointerAction, PointerEvent, WindowInput, LIMIT};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::atomic::{AtomicU64, Ordering},
};

pub const IMPORTS: &[&str] = &[
    "ALooper_forThread",
    "ALooper_prepare",
    "ALooper_acquire",
    "ALooper_release",
    "ALooper_wake",
    "ALooper_pollOnce",
    "ASensorManager_getInstance",
    "ASensorManager_getSensorList",
    "ASensorManager_getDefaultSensor",
    "ASensorManager_createEventQueue",
    "ASensorManager_destroyEventQueue",
    "ASensorEventQueue_enableSensor",
    "ASensorEventQueue_disableSensor",
    "ASensorEventQueue_setEventRate",
    "ASensorEventQueue_hasEvents",
    "ASensorEventQueue_getEvents",
    "ASensor_getMinDelay",
    "ASensor_getName",
    "ASensor_getResolution",
    "ASensor_getType",
    "ASensor_getVendor",
    "AInputQueue_attachLooper",
    "AInputQueue_detachLooper",
    "AInputQueue_hasEvents",
    "AInputQueue_getEvent",
    "AInputQueue_preDispatchEvent",
    "AInputQueue_finishEvent",
    "AInputEvent_getType",
    "AInputEvent_getSource",
    "AMotionEvent_getAction",
    "AMotionEvent_getPointerCount",
    "AMotionEvent_getPointerId",
    "AMotionEvent_getX",
    "AMotionEvent_getY",
    "AMotionEvent_getDownTime",
    "AMotionEvent_getEventTime",
    "AMotionEvent_getToolType",
    "AKeyEvent_getAction",
    "AKeyEvent_getFlags",
    "AKeyEvent_getKeyCode",
    "AKeyEvent_getMetaState",
    "AKeyEvent_getRepeatCount",
    "AKeyEvent_getScanCode",
    "AKeyEvent_getDownTime",
    "AKeyEvent_getEventTime",
    "AInputEvent_getDeviceId",
];

pub trait GuestIo {
    /// True only for an aligned, executable AArch64 guest target.
    fn executable(&self, pc: u64) -> bool;
    /// Must fail without a partial write if the whole 8-byte LP64 result is not writable.
    fn write_handle(&mut self, addr: u64, value: u64) -> bool;
    /// Optional LP64 looper outputs. Preflight all 4/4/8-byte guest ranges
    /// before writing any; omitted pointers are never touched.
    fn poll_outputs(
        &mut self,
        fd: Option<(u64, i32)>,
        events: Option<(u64, i32)>,
        data: Option<(u64, u64)>,
    ) -> bool {
        fd.is_none() && events.is_none() && data.is_none()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Void,
    X0(u64),
    /// Low bits of SIMD/FP return register S0, not W0.
    S0(u32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    InvalidHandle,
    InvalidPointerIndex,
    Memory,
    CallbackMode,
    InvalidCallback,
    InvalidFd,
    OutOfHandles,
    Protocol,
    Closed,
    Key,
    Full,
}
fn token() -> Result<u64, Error> {
    static NEXT: AtomicU64 = AtomicU64::new(0x4950_0000_0000_0001);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
        .map_err(|_| Error::OutOfHandles)
}
#[derive(Debug, Clone, Copy)]
struct Attach {
    generation: u64,
    code: u64,
    data: u64,
    ident: i32,
}
#[derive(Debug, Clone, Copy)]
struct Motion {
    event: PointerEvent,
    down_time: u64,
}
#[derive(Clone, Copy)]
struct Key {
    code: u32,
    down: bool,
    start: u64,
    now: u64,
    repeat: u32,
    cancelled: bool,
}
#[derive(Clone, Copy)]
enum Issued {
    Motion(Motion),
    Key(Key),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Callback {
    receipt: u64,
    pub guest_pc: u64,
    /// ALooper_callbackFunc(fd, events, data), via X0-X2. The fd is the
    /// runtime's registered Android guest queue fd, **never** a host fd.
    pub args: [u64; 3],
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finished {
    pub handled: u64,
    pub unhandled: u64,
}
pub struct GuestInput {
    window: WindowInput,
    queue: u64,
    looper: u64,
    looper_refs: u16,
    allow_noncallback: bool,
    wake: bool,
    sensor_manager: u64,
    attach: Option<Attach>,
    active: Option<(u64, u64)>,
    handed_out: BTreeMap<u64, Issued>,
    key_queue: VecDeque<Key>,
    key_active: BTreeMap<u32, Key>,
    key_delivered: BTreeMap<u32, Key>,
    finished: Finished,
    down_time: Option<u64>,
    last_delivered: Option<PointerEvent>,
    stopped: bool,
}
impl GuestInput {
    /// `thread_has_looper` describes whether the *current emulated thread*
    /// already has a host-provided Android looper (e.g. its main Activity thread).
    pub fn new(thread_has_looper: bool) -> Result<Self, Error> {
        Ok(Self {
            window: WindowInput::default(),
            queue: token()?,
            looper: if thread_has_looper { token()? } else { 0 },
            looper_refs: 0,
            allow_noncallback: false,
            wake: false,
            sensor_manager: token()?,
            attach: None,
            active: None,
            handed_out: BTreeMap::new(),
            key_queue: VecDeque::new(),
            key_active: BTreeMap::new(),
            key_delivered: BTreeMap::new(),
            finished: Finished::default(),
            down_time: None,
            last_delivered: None,
            stopped: false,
        })
    }
    pub fn queue(&self) -> u64 {
        self.queue
    }
    pub fn window_mut(&mut self) -> &mut WindowInput {
        &mut self.window
    }
    pub fn finished(&self) -> Finished {
        self.finished
    }
    /// Basic physical Android key code events from the focused owned window.
    /// Text/UTF-16 and IME composition are deliberately not treated as key downs.
    pub fn submit_key(&mut self, action: KeyAction, now: u64) -> Result<(), Error> {
        if self.stopped {
            return Err(Error::Closed);
        }
        self.window.check(now).map_err(|_| Error::Protocol)?;
        let (code, down) = match action {
            KeyAction::Down(k) => (k, true),
            KeyAction::Up(k) => (k, false),
            KeyAction::Utf16(_) => return Err(Error::Unsupported),
        };
        if !(1..=288).contains(&code) {
            return Err(Error::Key);
        }
        let old = self.key_active.get(&code).copied();
        if !down && old.is_none() {
            return Ok(());
        }
        let first = down && old.is_none();
        if first && self.key_active.len() >= 64 {
            return Err(Error::Full);
        }
        let reserve = self.key_active.len() + usize::from(first);
        // Reserve enough slots to release every accepted held key; a saturated
        // repeat stream cannot strand an accepted Down. Up consumes its reserve.
        if down && self.key_queue.len() + reserve >= LIMIT {
            return Err(Error::Full);
        }
        if self.key_queue.len() >= LIMIT {
            return Err(Error::Full);
        }
        let start = old.map_or(now, |o| o.start);
        let repeat = if down {
            old.map_or(0, |o| o.repeat.saturating_add(1).min(i32::MAX as u32))
        } else {
            0
        };
        let event = Key {
            code,
            down,
            start,
            now,
            repeat,
            cancelled: false,
        };
        if down {
            self.key_active.insert(code, event);
        } else {
            self.key_active.remove(&code);
        }
        self.key_queue.push_back(event);
        self.window.last_ns = now;
        Ok(())
    }
    fn pending(&self) -> bool {
        self.window.pending().next().is_some() || !self.key_queue.is_empty()
    }
    /// On pause/focus loss, discard unobserved mouse gestures instead of
    /// replaying taps after resume. If an Android Down already reached the
    /// guest, preserve exactly one Cancel for the next allowed dispatch.
    /// Callback registration and already-issued event handles stay valid.
    pub fn discard_pending(&mut self) {
        self.window.pointers.clear();
        self.window.keys.clear();
        self.window.active = None;
        self.key_queue.clear();
        self.key_active.clear();
        if !self.stopped {
            // Reconcile only presses that actually reached the guest. Any
            // undelivered Down is discarded; observed ones receive a cancelled Up.
            for key in self.key_delivered.values() {
                self.key_queue.push_back(Key {
                    down: false,
                    now: self.window.last_ns,
                    repeat: 0,
                    cancelled: true,
                    ..*key
                });
            }
            if let Some(e) = self.last_delivered {
                self.window.pointers.push_back(PointerEvent {
                    action: PointerAction::Cancel,
                    time_ns: self.window.last_ns,
                    ..e
                });
            }
        }
    }
    pub fn shutdown(&mut self) {
        self.stopped = true;
        self.looper_refs = 0;
        self.wake = false;
        self.attach = None;
        self.active = None;
        self.handed_out.clear();
        self.key_queue.clear();
        self.key_active.clear();
        self.key_delivered.clear();
        self.window = WindowInput::default();
        self.down_time = None;
        self.last_delivered = None;
    }
    /// Queue data is retained while detached. Do not spin if a callback
    /// returns without draining: re-arm via the runtime's normal looper pump.
    pub fn begin_callback(&mut self, guest_fd: i32) -> Result<Option<Callback>, Error> {
        if self.stopped {
            return Err(Error::Closed);
        }
        if guest_fd < 0 {
            return Err(Error::InvalidFd);
        }
        let Some(a) = self.attach else {
            return Ok(None);
        };
        if a.code == 0 || self.active.is_some() || !self.pending() || self.handed_out.len() >= LIMIT
        {
            return Ok(None);
        }
        let receipt = token()?;
        self.active = Some((receipt, a.generation));
        Ok(Some(Callback {
            receipt,
            guest_pc: a.code,
            args: [guest_fd as u64, 1, a.data],
        }))
    }
    pub fn complete_callback(&mut self, cb: Callback, keep: bool) -> Result<(), Error> {
        if self.stopped {
            return Err(Error::Closed);
        }
        let Some((receipt, generation)) = self.active else {
            return Err(Error::Protocol);
        };
        if cb.receipt != receipt {
            return Err(Error::Protocol);
        }
        self.active = None;
        // A callback can detach or replace itself while it runs.
        if !keep && self.attach.is_some_and(|a| a.generation == generation) {
            self.attach = None;
        }
        Ok(())
    }
    pub fn dispatch(
        &mut self,
        name: &str,
        x: [u64; 5],
        io: &mut impl GuestIo,
    ) -> Result<Value, Error> {
        use Value::{Void, S0, X0};
        if self.stopped {
            return Err(Error::Closed);
        }
        match name {
            "ALooper_forThread" => Ok(X0(self.looper)),
            "ALooper_prepare" => {
                if x[0] as u32 & !1 != 0 {
                    return Err(Error::Protocol);
                }
                if self.looper == 0 {
                    self.looper = token()?;
                }
                if x[0] as u32 & 1 != 0 {
                    self.allow_noncallback = true;
                }
                Ok(X0(self.looper))
            }
            "ALooper_acquire" | "ALooper_release" | "ALooper_wake" => {
                self.check_looper(x[0])?;
                match name {
                    "ALooper_acquire" => {
                        self.looper_refs = self.looper_refs.checked_add(1).ok_or(Error::Full)?
                    }
                    "ALooper_release" => {
                        self.looper_refs = self.looper_refs.checked_sub(1).ok_or(Error::Protocol)?
                    }
                    _ => self.wake = true,
                }
                Ok(Void)
            }
            "ALooper_pollOnce" => {
                if self.looper == 0 {
                    return Ok(X0((-4i32) as u32 as u64));
                }
                let empty_result = |io: &mut dyn GuestIo, ident: i32| {
                    if !io.poll_outputs(
                        (x[1] != 0).then_some((x[1], 0)),
                        (x[2] != 0).then_some((x[2], 0)),
                        (x[3] != 0).then_some((x[3], 0)),
                    ) {
                        return Err(Error::Memory);
                    }
                    Ok(X0(ident as u32 as u64))
                };
                if self.wake {
                    let result = empty_result(io, -1)?;
                    self.wake = false;
                    return Ok(result);
                }
                if let Some(a) = self
                    .attach
                    .filter(|_| self.pending() && self.handed_out.len() < LIMIT)
                {
                    if a.code != 0 {
                        // Actual guest callbacks execute only from the outer
                        // owner pump. A recursive poll cannot secretly run one.
                        return empty_result(io, -4);
                    }
                    if !io.poll_outputs(
                        (x[1] != 0).then_some((x[1], -1)),
                        (x[2] != 0).then_some((x[2], 1)),
                        (x[3] != 0).then_some((x[3], a.data)),
                    ) {
                        return Err(Error::Memory);
                    }
                    return Ok(X0(a.ident as u64));
                }
                // Match the reference's bounded owner-thread timeout. There
                // is no background Android fd poller or unbounded guest wait.
                let timeout = x[0] as u32 as i32;
                let wait = if timeout < 0 { 4 } else { timeout.min(4) };
                if wait > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(wait as u64));
                }
                empty_result(io, -3)
            }
            "ASensorManager_getInstance" => Ok(X0(self.sensor_manager)),
            "ASensorManager_getSensorList" => {
                self.check_sensor_manager(x[0])?;
                if x[1] == 0 || !io.write_handle(x[1], 0) {
                    return Err(Error::Memory);
                }
                Ok(X0(0))
            }
            "ASensorManager_getDefaultSensor" => {
                self.check_sensor_manager(x[0])?;
                Ok(X0(0))
            }
            "ASensorManager_createEventQueue" => {
                self.check_sensor_manager(x[0])?;
                self.check_looper(x[1])?;
                // Explicitly zero sensors exposed on this owned virtual device.
                // No fabricated hardware identity, queue, orientation or readings.
                Ok(X0(0))
            }
            "ASensorManager_destroyEventQueue" => {
                self.check_sensor_manager(x[0])?;
                Ok(X0((-22i32) as u32 as u64))
            }
            "ASensorEventQueue_getEvents" => Ok(X0((-22i64) as u64)),
            _ if name.starts_with("ASensorEventQueue_") && IMPORTS.contains(&name) => {
                Ok(X0((-22i32) as u32 as u64))
            }
            _ if name.starts_with("ASensor_") && IMPORTS.contains(&name) => {
                Err(Error::InvalidHandle)
            }
            "AInputQueue_attachLooper" => {
                self.check_queue(x[0])?;
                if self.looper == 0 || x[1] != self.looper {
                    return Err(Error::InvalidHandle);
                }
                let ident = x[2] as u32 as i32;
                if x[3] == 0 {
                    if !self.allow_noncallback || ident < 0 {
                        return Err(Error::CallbackMode);
                    }
                } else if x[3] & 3 != 0 || !io.executable(x[3]) {
                    return Err(Error::InvalidCallback);
                }
                self.attach = Some(Attach {
                    generation: token()?,
                    code: x[3],
                    data: x[4],
                    ident,
                });
                Ok(Void)
            }
            "AInputQueue_detachLooper" => {
                self.check_queue(x[0])?;
                self.attach = None;
                Ok(Void)
            }
            "AInputQueue_hasEvents" => {
                self.check_queue(x[0])?;
                Ok(X0(u64::from(self.pending())))
            }
            "AInputQueue_getEvent" => {
                self.check_queue(x[0])?;
                if !self.pending() || self.handed_out.len() >= LIMIT {
                    return Ok(X0((-11i32) as u32 as u64));
                }
                let motion = self.window.pending().next().copied();
                // Merge timestamp order; ties deterministically prefer pointer.
                let key = self
                    .key_queue
                    .front()
                    .copied()
                    .filter(|k| motion.is_none_or(|m| k.now < m.time_ns));
                let event = if let Some(k) = key {
                    Issued::Key(k)
                } else {
                    let e = motion.ok_or(Error::Protocol)?;
                    let down_time = match e.action {
                        PointerAction::Down => e.time_ns,
                        _ => self.down_time.ok_or(Error::Protocol)?,
                    };
                    Issued::Motion(Motion {
                        event: e,
                        down_time,
                    })
                };
                let handle = token()?;
                if x[1] == 0 || !io.write_handle(x[1], handle) {
                    return Err(Error::Memory);
                }
                match event {
                    Issued::Key(k) => {
                        self.key_queue.pop_front();
                        if k.down {
                            self.key_delivered.insert(k.code, k);
                        } else {
                            self.key_delivered.remove(&k.code);
                        }
                    }
                    Issued::Motion(m) => {
                        let e = m.event;
                        self.window.acknowledge(e).map_err(|_| Error::Protocol)?;
                        self.last_delivered = match e.action {
                            PointerAction::Up | PointerAction::Cancel => None,
                            _ => Some(e),
                        };
                        self.down_time = match e.action {
                            PointerAction::Up | PointerAction::Cancel => None,
                            _ => Some(m.down_time),
                        };
                    }
                }
                self.handed_out.insert(handle, event);
                Ok(X0(0))
            }
            "AInputQueue_preDispatchEvent" | "AInputQueue_finishEvent" => {
                self.check_queue(x[0])?;
                if !self.handed_out.contains_key(&x[1]) {
                    return Err(Error::InvalidHandle);
                }
                // Synthetic touchscreen motion is not intercepted by an IME.
                if name == "AInputQueue_preDispatchEvent" {
                    return Ok(X0(0));
                }
                self.handed_out.remove(&x[1]);
                if x[2] as u32 == 0 {
                    self.finished.unhandled = self.finished.unhandled.saturating_add(1);
                } else {
                    self.finished.handled = self.finished.handled.saturating_add(1);
                }
                Ok(Void)
            }
            _ if IMPORTS.contains(&name) => {
                let issued = self.handed_out.get(&x[0]).ok_or(Error::InvalidHandle)?;
                if name == "AInputEvent_getDeviceId" {
                    return Ok(X0(0));
                }
                if let Issued::Key(k) = issued {
                    return match name {
                        "AInputEvent_getType" => Ok(X0(1)),
                        "AInputEvent_getSource" => Ok(X0(0x101)),
                        "AKeyEvent_getAction" => Ok(X0(u64::from(!k.down))),
                        "AKeyEvent_getFlags" => Ok(X0(if k.cancelled { 0x20 } else { 0 })),
                        "AKeyEvent_getKeyCode" => Ok(X0(u64::from(k.code))),
                        // No fabricated host scan code/modifier/IME metadata.
                        "AKeyEvent_getMetaState" | "AKeyEvent_getScanCode" => Ok(X0(0)),
                        "AKeyEvent_getRepeatCount" => Ok(X0(u64::from(k.repeat))),
                        "AKeyEvent_getDownTime" => Ok(X0(k.start)),
                        "AKeyEvent_getEventTime" => Ok(X0(k.now)),
                        _ => Err(Error::Key),
                    };
                }
                let Issued::Motion(m) = issued else {
                    unreachable!()
                };
                let e = &m.event;
                match name {
                    "AInputEvent_getType" => Ok(X0(2)), // AINPUT_EVENT_TYPE_MOTION
                    "AInputEvent_getSource" => Ok(X0(0x1002)), // AINPUT_SOURCE_TOUCHSCREEN
                    "AMotionEvent_getAction" => Ok(X0(match e.action {
                        PointerAction::Down => 0,
                        PointerAction::Up => 1,
                        PointerAction::Move => 2,
                        PointerAction::Cancel => 3,
                    })),
                    "AMotionEvent_getPointerCount" => Ok(X0(1)),
                    "AMotionEvent_getDownTime" => Ok(X0(m.down_time)),
                    "AMotionEvent_getEventTime" => Ok(X0(e.time_ns)),
                    _ if x[1] != 0 => Err(Error::InvalidPointerIndex),
                    "AMotionEvent_getX" => Ok(S0((e.x as f32).to_bits())),
                    "AMotionEvent_getY" => Ok(S0((e.y as f32).to_bits())),
                    "AMotionEvent_getPointerId" => Ok(X0(0)),
                    "AMotionEvent_getToolType" => Ok(X0(1)), // AMOTION_EVENT_TOOL_TYPE_FINGER
                    _ => Err(Error::Unsupported),
                }
            }
            _ => Err(Error::Unsupported),
        }
    }
    fn check_looper(&self, l: u64) -> Result<(), Error> {
        if self.looper != 0 && l == self.looper {
            Ok(())
        } else {
            Err(Error::InvalidHandle)
        }
    }
    fn check_sensor_manager(&self, l: u64) -> Result<(), Error> {
        if l == self.sensor_manager {
            Ok(())
        } else {
            Err(Error::InvalidHandle)
        }
    }
    fn check_queue(&self, q: u64) -> Result<(), Error> {
        if self.queue == q {
            Ok(())
        } else {
            Err(Error::InvalidHandle)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Viewport;

    #[derive(Default)]
    struct Io(u64);
    impl GuestIo for Io {
        fn executable(&self, pc: u64) -> bool {
            pc == 0x2000 || pc == 0x2100
        }
        fn write_handle(&mut self, p: u64, v: u64) -> bool {
            if p != 0x3000 {
                return false;
            }
            self.0 = v;
            true
        }
    }
    fn submit(i: &mut GuestInput, a: PointerAction, t: u64) {
        let v = Viewport::new(100, 80).unwrap();
        i.window_mut().submit_pointer(a, (-1, 64), v, v, t).unwrap();
    }
    fn attach(i: &mut GuestInput, io: &mut Io, pc: u64) {
        let Value::X0(l) = i.dispatch("ALooper_forThread", [0; 5], io).unwrap() else {
            panic!()
        };
        i.dispatch(
            "AInputQueue_attachLooper",
            [i.queue(), l, (-2i32) as u32 as u64, pc, 0x12],
            io,
        )
        .unwrap();
    }
    #[test]
    fn actual_host_fifo_to_android_motion_one_ack() {
        let mut i = GuestInput::new(true).unwrap();
        let mut m = Io::default();
        let q = i.queue();
        attach(&mut i, &mut m, 0x2000);
        assert_eq!(i.begin_callback(10), Ok(None));
        submit(&mut i, PointerAction::Down, 50);
        submit(&mut i, PointerAction::Move, 55);
        submit(&mut i, PointerAction::Up, 70);
        let cb = i.begin_callback(10).unwrap().unwrap();
        assert_eq!((cb.guest_pc, cb.args), (0x2000, [10, 1, 0x12]));
        assert_eq!(i.begin_callback(10), Ok(None));
        assert_eq!(
            i.dispatch("AInputQueue_getEvent", [q, 0xdead, 0, 0, 0], &mut m),
            Err(Error::Memory)
        );
        let mut held = vec![];
        for (action, time) in [(0, 50), (2, 55), (1, 70)] {
            assert_eq!(
                i.dispatch("AInputQueue_getEvent", [q, 0x3000, 0, 0, 0], &mut m),
                Ok(Value::X0(0))
            );
            let h = m.0;
            held.push(h);
            for (name, expected) in [
                ("AInputEvent_getType", Value::X0(2)),
                ("AInputEvent_getSource", Value::X0(0x1002)),
                ("AMotionEvent_getAction", Value::X0(action)),
                ("AMotionEvent_getPointerCount", Value::X0(1)),
                ("AMotionEvent_getPointerId", Value::X0(0)),
                ("AMotionEvent_getX", Value::S0((-1.0f32).to_bits())),
                ("AMotionEvent_getY", Value::S0(64.0f32.to_bits())),
                ("AMotionEvent_getDownTime", Value::X0(50)),
                ("AMotionEvent_getEventTime", Value::X0(time)),
            ] {
                assert_eq!(i.dispatch(name, [h, 0, 0, 0, 0], &mut m), Ok(expected));
            }
            assert_eq!(
                i.dispatch("AMotionEvent_getX", [h, 1, 0, 0, 0], &mut m),
                Err(Error::InvalidPointerIndex)
            );
            assert_eq!(
                i.dispatch("AInputQueue_preDispatchEvent", [q, h, 0, 0, 0], &mut m),
                Ok(Value::X0(0))
            );
        }
        for (h, handled) in held.into_iter().zip([1, 0, 1]) {
            assert_eq!(
                i.dispatch("AInputQueue_finishEvent", [q, h, handled, 0, 0], &mut m),
                Ok(Value::Void)
            );
            assert_eq!(
                i.dispatch("AInputEvent_getType", [h, 0, 0, 0, 0], &mut m),
                Err(Error::InvalidHandle)
            );
        }
        assert_eq!(
            i.finished(),
            Finished {
                handled: 2,
                unhandled: 1
            }
        );
        assert_eq!(
            i.dispatch("AInputQueue_getEvent", [q, 0x3000, 0, 0, 0], &mut m),
            Ok(Value::X0((-11i32) as u32 as u64))
        );
        i.complete_callback(cb, true).unwrap();
        assert_eq!(i.complete_callback(cb, true), Err(Error::Protocol));
        assert_eq!(i.begin_callback(10), Ok(None));
    }
    #[test]
    fn attachment_generation_and_no_phantom_callbacks() {
        let (mut i, mut m) = (GuestInput::new(true).unwrap(), Io::default());
        let q = i.queue();
        let Value::X0(l) = i.dispatch("ALooper_forThread", [0; 5], &mut m).unwrap() else {
            panic!()
        };
        submit(&mut i, PointerAction::Down, 1);
        assert_eq!(i.begin_callback(8), Ok(None));
        assert_eq!(
            i.dispatch("AInputQueue_attachLooper", [q, l, 5, 0, 0], &mut m),
            Err(Error::CallbackMode)
        );
        assert_eq!(
            i.dispatch("AInputQueue_attachLooper", [q, l, 5, 0x2004, 0], &mut m),
            Err(Error::InvalidCallback)
        );
        attach(&mut i, &mut m, 0x2000);
        assert_eq!(i.begin_callback(-1), Err(Error::InvalidFd));
        let cb = i.begin_callback(8).unwrap().unwrap();
        i.dispatch("AInputQueue_detachLooper", [q, 0, 0, 0, 0], &mut m)
            .unwrap();
        attach(&mut i, &mut m, 0x2100);
        i.complete_callback(cb, false).unwrap(); // must not unregister replacement
        let cb2 = i.begin_callback(9).unwrap().unwrap();
        assert_eq!(cb2.guest_pc, 0x2100);
        i.complete_callback(cb2, false).unwrap();
        assert_eq!(i.begin_callback(9), Ok(None));
        i.shutdown();
        assert_eq!(i.begin_callback(8), Err(Error::Closed));
        assert_eq!(
            i.dispatch("ALooper_forThread", [0; 5], &mut m),
            Err(Error::Closed)
        );
        let mut other = GuestInput::new(false).unwrap();
        assert_ne!(q, other.queue());
        assert_eq!(
            other.dispatch("ALooper_forThread", [0; 5], &mut m),
            Ok(Value::X0(0))
        );
        assert_eq!(
            other.dispatch("AInputQueue_hasEvents", [q, 0, 0, 0, 0], &mut m),
            Err(Error::InvalidHandle)
        );
    }
}

#[cfg(test)]
mod suspend_tests {
    use super::*;
    use crate::Viewport;
    struct Slot(u64);
    impl GuestIo for Slot {
        fn executable(&self, _: u64) -> bool {
            true
        }
        fn write_handle(&mut self, p: u64, v: u64) -> bool {
            if p == 0 {
                return false;
            }
            self.0 = v;
            true
        }
    }
    #[test]
    fn suspension_drops_unseen_taps_but_cancels_already_delivered_down() {
        let mut s = GuestInput::new(true).unwrap();
        let mut out = Slot(0);
        let view = Viewport::new(4, 4).unwrap();
        let q = s.queue();
        let Value::X0(looper) = s.dispatch("ALooper_forThread", [0; 5], &mut out).unwrap() else {
            panic!()
        };
        s.dispatch("AInputQueue_attachLooper", [q, looper, 0, 4, 0], &mut out)
            .unwrap();
        for (a, t) in [(PointerAction::Down, 5), (PointerAction::Up, 6)] {
            s.window_mut()
                .submit_pointer(a, (1, 1), view, view, t)
                .unwrap();
        }
        s.discard_pending();
        assert!(s.begin_callback(7).unwrap().is_none());
        s.window_mut()
            .submit_pointer(PointerAction::Down, (1, 2), view, view, 7)
            .unwrap();
        s.dispatch("AInputQueue_getEvent", [q, 4, 0, 0, 0], &mut out)
            .unwrap();
        let down = out.0;
        s.window_mut()
            .submit_pointer(PointerAction::Up, (2, 2), view, view, 9)
            .unwrap();
        s.discard_pending();
        s.discard_pending(); // coalesces, never duplicates
        assert_eq!(s.window.pending().count(), 1);
        assert_eq!(
            s.dispatch("AMotionEvent_getAction", [down, 0, 0, 0, 0], &mut out),
            Ok(Value::X0(0))
        );
        let cb = s.begin_callback(7).unwrap().unwrap();
        assert_eq!(
            s.dispatch("AInputQueue_getEvent", [q, 4, 0, 0, 0], &mut out),
            Ok(Value::X0(0))
        );
        let cancel = out.0;
        assert_ne!(cancel, down);
        assert_eq!(
            s.dispatch("AMotionEvent_getAction", [cancel, 0, 0, 0, 0], &mut out),
            Ok(Value::X0(3))
        );
        assert_eq!(
            s.dispatch("AMotionEvent_getDownTime", [cancel, 0, 0, 0, 0], &mut out),
            Ok(Value::X0(7))
        );
        assert_eq!(
            s.dispatch("AMotionEvent_getEventTime", [cancel, 0, 0, 0, 0], &mut out),
            Ok(Value::X0(9))
        );
        s.complete_callback(cb, true).unwrap();
        s.discard_pending();
        assert!(s.begin_callback(7).unwrap().is_none());
    }
}

#[cfg(test)]
mod key_capacity {
    use super::*;
    #[test]
    fn every_held_key_can_release_after_repeat_saturation() {
        let mut q = GuestInput::new(true).unwrap();
        for code in 1..=64 {
            q.submit_key(KeyAction::Down(code), 1).unwrap();
        }
        assert_eq!(q.submit_key(KeyAction::Down(65), 2), Err(Error::Full));
        let mut count = 0;
        for _ in 0..LIMIT {
            if q.submit_key(KeyAction::Down(29), 2).is_err() {
                break;
            }
            count += 1;
        }
        assert_eq!(count, LIMIT - 2 * 64);
        for code in 1..=64 {
            q.submit_key(KeyAction::Up(code), 3).unwrap();
        }
        assert_eq!(q.key_queue.len(), LIMIT);
        q.discard_pending();
        assert!(!q.pending());
        assert_eq!(
            q.submit_key(KeyAction::Utf16(0xd800), 4),
            Err(Error::Unsupported)
        );
        assert_eq!(q.submit_key(KeyAction::Down(29), 2), Err(Error::Protocol));
    }
}

#[cfg(test)]
mod looper_controls {
    use super::*;
    struct Sink {
        ok: bool,
        seen: Option<(i32, i32, u64)>,
    }
    impl GuestIo for Sink {
        fn executable(&self, p: u64) -> bool {
            p == 0x2000
        }
        fn write_handle(&mut self, _: u64, _: u64) -> bool {
            self.ok
        }
        fn poll_outputs(
            &mut self,
            fd: Option<(u64, i32)>,
            events: Option<(u64, i32)>,
            data: Option<(u64, u64)>,
        ) -> bool {
            if !self.ok {
                return false;
            }
            self.seen = Some((fd.unwrap().1, events.unwrap().1, data.unwrap().1));
            true
        }
    }
    #[test]
    fn readiness_survives_refused_outputs_without_zero_pc_callback() {
        let mut q = GuestInput::new(false).unwrap();
        let mut sink = Sink {
            ok: false,
            seen: None,
        };
        let Value::X0(l) = q
            .dispatch("ALooper_prepare", [1, 0, 0, 0, 0], &mut sink)
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(
            q.dispatch("ALooper_release", [l, 0, 0, 0, 0], &mut sink),
            Err(Error::Protocol)
        );
        q.dispatch(
            "AInputQueue_attachLooper",
            [q.queue(), l, 7, 0, 0x1234],
            &mut sink,
        )
        .unwrap();
        q.submit_key(KeyAction::Down(29), 1).unwrap();
        assert_eq!(q.begin_callback(7), Ok(None));
        assert_eq!(
            q.dispatch("ALooper_pollOnce", [0, 4, 8, 16, 0], &mut sink),
            Err(Error::Memory)
        );
        sink.ok = true;
        assert_eq!(
            q.dispatch("ALooper_pollOnce", [0, 4, 8, 16, 0], &mut sink),
            Ok(Value::X0(7))
        );
        assert_eq!(sink.seen, Some((-1, 1, 0x1234)));
        q.dispatch("ALooper_wake", [l, 0, 0, 0, 0], &mut sink)
            .unwrap();
        sink.ok = false;
        assert_eq!(
            q.dispatch("ALooper_pollOnce", [0, 4, 8, 16, 0], &mut sink),
            Err(Error::Memory)
        );
        sink.ok = true;
        assert_eq!(
            q.dispatch("ALooper_pollOnce", [0, 4, 8, 16, 0], &mut sink),
            Ok(Value::X0((-1i32) as u32 as u64))
        );
        assert_eq!(sink.seen, Some((0, 0, 0)));

        q.shutdown();
        assert_eq!(
            q.dispatch("ALooper_wake", [l, 0, 0, 0, 0], &mut sink),
            Err(Error::Closed)
        );
    }
}
