//! One explicitly owned game-window controller. Host-independent Android mappings,
//! release reservation, axis normalization and disconnect semantics all live in Rust.
use super::{Call, Event, Key, Outcome, Queue, MAX_PENDING};
const PAD_SOURCE: u32 = 0x401;
pub(super) const STICK_SOURCE: u32 = 0x01000010;
const CODES: [i32; 15] = [
    96, 97, 99, 100, 109, 110, 108, 106, 107, 102, 103, 19, 20, 21, 22,
];
#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Report {
    pub connected: u32,
    pub buttons: u32,
    pub axes: [i16; 6],
}
#[derive(Default)]
pub(super) struct Pad {
    mask: u32,
    axes: Axes,
    times: [i64; 15],
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Axes {
    raw: [i16; 6],
    hat: [i8; 2],
}
impl Axes {
    fn value(&self, k: i32) -> f32 {
        let signed = |x: i16| {
            if x < 0 {
                f32::from(x) / 32768.0
            } else {
                f32::from(x) / 32767.0
            }
        };
        let pos = |x: i16| f32::from(x.max(0)) / 32767.0;
        match k {
            0 => signed(self.raw[0]),
            1 => signed(self.raw[1]),
            11 => signed(self.raw[2]),
            14 => signed(self.raw[3]),
            15 => f32::from(self.hat[0]),
            16 => f32::from(self.hat[1]),
            17 | 23 => pos(self.raw[4]),
            18 | 22 => pos(self.raw[5]),
            _ => 0.0,
        }
    }
}
pub(super) struct Stick {
    axes: Axes,
    time: i64,
}
impl Stick {
    pub fn query(&self, c: &mut Call, name: &str) -> Outcome {
        match name {
            "AMotionEvent_getAction" => c.ret_int(2),
            "AMotionEvent_getPointerCount" => c.ret(1),
            "AMotionEvent_getHistorySize" => c.ret(0),
            "AMotionEvent_getDownTime" => c.ret(0), // no touch-down for a joystick
            "AMotionEvent_getEventTime" => c.ret(self.time as u64),
            "AMotionEvent_getAxisValue" if c.x(2) == 0 => c.ret_s(self.axes.value(c.x(1) as i32)),
            "AMotionEvent_getX" | "AMotionEvent_getRawX" if c.x(1) == 0 => {
                c.ret_s(self.axes.value(0))
            }
            "AMotionEvent_getY" | "AMotionEvent_getRawY" if c.x(1) == 0 => {
                c.ret_s(self.axes.value(1))
            }
            "AMotionEvent_getPointerId" | "AMotionEvent_getToolType" if c.x(1) == 0 => c.ret_int(0),
            "AMotionEvent_getPressure" if c.x(1) == 0 => c.ret_s(0.0),
            _ => Err("invalid or unsupported Android joystick query".into()),
        }
    }
}
impl Pad {
    pub fn reserved(&self) -> usize {
        self.mask.count_ones() as usize + usize::from(self.axes != Axes::default())
    }
}
impl Queue {
    pub(super) fn pad_sample(&mut self, s: Report, time: i64) -> Result<bool, String> {
        self.check_time(time)?;
        if s.connected > 1 || s.buttons >> 15 != 0 || s.axes[4] < 0 || s.axes[5] < 0 {
            return Err("invalid host gamepad observation".into());
        }
        let flag = |n: u32| ((s.buttons >> n) & 1) as i8;
        let (mask, axes) = if s.connected == 1 {
            (
                s.buttons,
                Axes {
                    raw: s.axes,
                    hat: [flag(14) - flag(13), flag(12) - flag(11)],
                },
            )
        } else {
            (0, Axes::default())
        };
        let diff = self.pad.mask ^ mask;
        let changed_axes = axes != self.pad.axes;
        if diff == 0 && !changed_axes {
            return Ok(false);
        }
        let added = diff.count_ones() as usize + usize::from(changed_axes);
        // Reserve a neutral axes event and individual releases. An unchanged held button
        // creates no repeats. A disconnection/cancellation needs no unreserved slots.
        let reserved = self.contacts.len()
            + self.keys_down.len()
            + mask.count_ones() as usize
            + usize::from(axes != Axes::default());
        if self.pending.len() + added + reserved > MAX_PENDING {
            return Err("gamepad queue full (releases reserved)".into());
        }
        for (index, code) in CODES.iter().enumerate() {
            let bit = 1u32 << index;
            if diff & bit == 0 {
                continue;
            }
            let down = mask & bit != 0;
            if down {
                self.pad.times[index] = time
            }
            self.enqueue(Event::PadKey(Key {
                action: i32::from(!down),
                code: *code,
                down: self.pad.times[index],
                time,
                repeat: 0,
                flags: if s.connected == 0 { 32 } else { 0 },
            }));
        }
        if changed_axes {
            self.enqueue(Event::Stick(Stick { axes, time }));
        }
        self.pad.mask = mask;
        self.pad.axes = axes;
        self.last_time = time;
        Ok(true)
    }
}
pub(super) fn source(e: &Event) -> u32 {
    match e {
        Event::PadKey(_) => PAD_SOURCE,
        Event::Stick(_) => STICK_SOURCE,
        Event::Key(_) => super::SOURCE_KEYBOARD,
        Event::Motion(_) => super::SOURCE_TOUCHSCREEN,
    }
}
