//! Owner-thread input translation shared by native window backends. No guest calls
//! occur inside window callbacks. Pointer delivery needs FIFO acknowledgement;
//! UTF-16/key transitions are drained once, as in the Windows reference runtime.
#![forbid(unsafe_code)]
pub mod guest;
use std::{collections::VecDeque, marker::PhantomData, rc::Rc};

pub const LIMIT: usize = 256;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputError {
    InvalidViewport,
    CoordinateOverflow,
    ClockRegressed,
    QueueFull,
    OutOfOrder,
    Closed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    Down,
    Up,
    Move,
    Cancel,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Utf16(u16),
    Down(u32),
    Up(u32),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub action: KeyAction,
    pub time_ns: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerEvent {
    pub action: PointerAction,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub time_ns: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    width: i32,
    height: i32,
}
impl Viewport {
    pub fn new(width: i32, height: i32) -> Result<Self, InputError> {
        if width <= 0 || height <= 0 {
            Err(InputError::InvalidViewport)
        } else {
            Ok(Self { width, height })
        }
    }
    /// Coordinates relative to the aspect-fit display child; points outside the
    /// child remain outside during capture (do not turn them into edge taps).
    pub fn map(self, local: (i32, i32), logical: Viewport) -> Result<(i32, i32), InputError> {
        let scale = |x: i32, l: i32, c: i32| {
            i32::try_from((i64::from(x) * i64::from(l)).div_euclid(i64::from(c)))
                .map_err(|_| InputError::CoordinateOverflow)
        };
        Ok((
            scale(local.0, logical.width, self.width)?,
            scale(local.1, logical.height, self.height)?,
        ))
    }
}
#[derive(Default, Debug)]
pub struct WindowInput {
    pointers: VecDeque<PointerEvent>,
    keys: Vec<KeyEvent>,
    active: Option<PointerEvent>,
    last_ns: u64,
    closed: bool,
    _owner_thread: PhantomData<Rc<()>>,
}
impl WindowInput {
    fn check(&self, time_ns: u64) -> Result<(), InputError> {
        if self.closed {
            Err(InputError::Closed)
        } else if time_ns < self.last_ns {
            Err(InputError::ClockRegressed)
        } else {
            Ok(())
        }
    }
    pub fn submit_pointer(
        &mut self,
        action: PointerAction,
        point: (i32, i32),
        client: Viewport,
        logical: Viewport,
        now: u64,
    ) -> Result<(), InputError> {
        self.check(now)?;
        if action == PointerAction::Cancel {
            return self.focus_lost(now);
        }
        if (action == PointerAction::Down) == self.active.is_some() {
            return Ok(());
        }
        let (x, y) = client.map(point, logical)?;
        self.append(PointerEvent {
            action,
            x,
            y,
            width: logical.width,
            height: logical.height,
            time_ns: now,
        })
    }
    fn append(&mut self, e: PointerEvent) -> Result<(), InputError> {
        // Keep one FIFO slot available to release any accepted capture,
        // even if its pointer stream has saturated the queue.
        let limit = match e.action {
            PointerAction::Down | PointerAction::Move => LIMIT - 1,
            PointerAction::Up | PointerAction::Cancel => LIMIT,
        };
        if e.action == PointerAction::Move
            && self.pointers.back().map(|p| p.action) == Some(PointerAction::Move)
        {
            *self.pointers.back_mut().expect("back is a move") = e;
        } else if self.pointers.len() >= limit {
            return Err(InputError::QueueFull);
        } else {
            self.pointers.push_back(e);
        }
        self.active = match e.action {
            PointerAction::Down | PointerAction::Move => Some(e),
            _ => None,
        };
        self.last_ns = e.time_ns;
        Ok(())
    }
    pub fn focus_lost(&mut self, now: u64) -> Result<(), InputError> {
        self.check(now)?;
        if let Some(e) = self.active {
            self.append(PointerEvent {
                action: PointerAction::Cancel,
                time_ns: now,
                ..e
            })?;
        }
        self.last_ns = now;
        Ok(())
    }
    pub fn request_close(&mut self, now: u64) -> Result<(), InputError> {
        if self.closed {
            return Ok(());
        }
        // Close must not get stuck behind a full queue. Surface any missing
        // cancellation as an explicit error while still stopping new input.
        let cancel = self.focus_lost(now);
        self.closed = true;
        self.active = None;
        cancel
    }
    pub fn closed(&self) -> bool {
        self.closed
    }
    pub fn pending(&self) -> impl Iterator<Item = &PointerEvent> {
        self.pointers.iter()
    }
    pub fn acknowledge(&mut self, e: PointerEvent) -> Result<(), InputError> {
        if self.pointers.front() != Some(&e) {
            return Err(InputError::OutOfOrder);
        }
        self.pointers.pop_front();
        Ok(())
    }
    pub fn submit_key(&mut self, action: KeyAction, now: u64) -> Result<(), InputError> {
        self.check(now)?;
        if self.keys.len() >= LIMIT {
            return Err(InputError::QueueFull);
        }
        self.keys.push(KeyEvent {
            action,
            time_ns: now,
        });
        self.last_ns = now;
        Ok(())
    }
    pub fn drain_keys(&mut self) -> impl Iterator<Item = KeyEvent> + '_ {
        self.keys.drain(..)
    }
}
pub fn win32_nav_key(vk: u32) -> Option<u32> {
    Some(match vk {
        8 => 67,
        13 => 66,
        27 => 4,
        46 => 112,
        37 => 21,
        38 => 19,
        39 => 22,
        40 => 20,
        _ => return None,
    })
}
pub fn ascii_android_key(c: u8) -> Option<u32> {
    Some(match c {
        b'a'..=b'z' => 29 + u32::from(c - b'a'),
        b'A'..=b'Z' => 29 + u32::from(c - b'A'),
        b'0'..=b'9' => 7 + u32::from(c - b'0'),
        b' ' => 62,
        _ => return None,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coordinates_moves_and_fifo() {
        let c = Viewport::new(400, 200).unwrap();
        let g = Viewport::new(100, 100).unwrap();
        let mut w = WindowInput::default();
        for (t, action, pt) in [
            (0, PointerAction::Move, (0, 0)),
            (1, PointerAction::Down, (20, 10)),
            (2, PointerAction::Move, (40, 20)),
            (3, PointerAction::Move, (-12, 220)),
        ] {
            w.submit_pointer(action, pt, c, g, t).unwrap();
        }
        w.focus_lost(4).unwrap();
        let q: Vec<_> = w.pending().copied().collect();
        assert_eq!(q.len(), 3);
        assert_eq!((q[1].x, q[1].y, q[1].time_ns), (-3, 110, 3));
        assert_eq!(q[2].action, PointerAction::Cancel);
        assert_eq!(w.acknowledge(q[1]), Err(InputError::OutOfOrder));
        for p in q {
            w.acknowledge(p).unwrap();
        }
        w.request_close(5).unwrap();
        assert_eq!(
            w.submit_key(KeyAction::Down(13), 6),
            Err(InputError::Closed)
        );
    }
    #[test]
    fn capacity_time_and_utf16_units() {
        let mut w = WindowInput::default();
        for i in 0..LIMIT {
            w.submit_key(KeyAction::Utf16(0xd800), i as u64).unwrap();
        }
        assert_eq!(
            w.submit_key(KeyAction::Utf16(0xdc00), 300),
            Err(InputError::QueueFull)
        );
        assert_eq!(w.drain_keys().count(), LIMIT);
        assert_eq!(
            w.submit_key(KeyAction::Up(13), 0),
            Err(InputError::ClockRegressed)
        );
        assert_eq!(w.drain_keys().count(), 0);
        assert_eq!(win32_nav_key(27), Some(4));
        assert_eq!(ascii_android_key(b'A'), Some(29));
    }
    #[test]
    fn captured_points_outside_a_downscaled_child_stay_outside() {
        let c = Viewport::new(400, 200).unwrap();
        let l = Viewport::new(100, 100).unwrap();
        assert_eq!(c.map((-1, -1), l), Ok((-1, -1)));
        assert_eq!(c.map((399, 199), l), Ok((99, 99)));
        assert_eq!(c.map((400, 200), l), Ok((100, 100)));
    }
    #[test]
    fn saturated_gesture_keeps_room_for_release() {
        let mut w = WindowInput::default();
        let e = Viewport::new(64, 64).unwrap();
        for _ in 0..(LIMIT / 2 - 1) {
            w.submit_pointer(PointerAction::Down, (1, 1), e, e, 0)
                .unwrap();
            w.submit_pointer(PointerAction::Up, (1, 1), e, e, 0)
                .unwrap();
        }
        w.submit_pointer(PointerAction::Down, (1, 1), e, e, 1)
            .unwrap();
        assert_eq!(
            w.submit_pointer(PointerAction::Move, (2, 2), e, e, 1),
            Err(InputError::QueueFull)
        );
        w.focus_lost(2).unwrap();
        assert_eq!(w.pending().count(), LIMIT);
        assert_eq!(w.pending().last().unwrap().action, PointerAction::Cancel);
        w.request_close(2).unwrap();
        assert!(w.closed());
    }
    #[test]
    fn invalid_viewport_and_overflow() {
        assert!(Viewport::new(0, 100).is_err());
        assert_eq!(
            Viewport::new(1, 1)
                .unwrap()
                .map((i32::MAX, 0), Viewport::new(i32::MAX, 1).unwrap()),
            Err(InputError::CoordinateOverflow)
        );
    }
}
