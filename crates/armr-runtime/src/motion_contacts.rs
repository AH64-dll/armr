//! Android motion-sequence ownership. Host contact IDs never become guest handles.
//! A motion keeps a full ordered snapshot, including the contact being released.
use std::collections::VecDeque;
pub(super) const MAX_POINTS: usize = 10;
const HISTORY: usize = 16;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Origin {
    Mouse,
    Touch(i64),
}
#[derive(Clone, Copy)]
pub(super) struct Observation {
    pub source: Origin,
    pub finger: i64,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}
#[derive(Default, Clone, Copy)]
pub(super) struct Point {
    raw: i64,
    pub id: i32,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}
// Inline storage avoids allocating two point vectors for each mouse/finger
// update. Optional historical samples allocate only when adjacent moves merge.
#[derive(Clone, Copy, Default)]
pub(super) struct Points {
    items: [Point; MAX_POINTS],
    len: u8,
}
impl std::ops::Deref for Points {
    type Target = [Point];
    fn deref(&self) -> &[Point] {
        &self.items[..usize::from(self.len)]
    }
}
impl std::ops::DerefMut for Points {
    fn deref_mut(&mut self) -> &mut [Point] {
        &mut self.items[..usize::from(self.len)]
    }
}
impl Points {
    fn push(&mut self, p: Point) {
        debug_assert!(self.len() < MAX_POINTS);
        self.items[usize::from(self.len)] = p;
        self.len += 1;
    }
    fn remove(&mut self, i: usize) {
        let n = self.len();
        self.items.copy_within(i + 1..n, i);
        self.len -= 1;
    }
    fn clear(&mut self) {
        self.len = 0;
    }
}
#[derive(Clone)]
pub(super) struct Frame {
    pub points: Points,
    pub time: i64,
}
pub(super) struct Motion {
    pub action: i32,
    pub down: i64,
    pub frame: Frame,
    pub history: VecDeque<Frame>,
}
impl Motion {
    pub fn merge(&mut self, next: Self) {
        debug_assert!(self.action == 2 && next.action == 2);
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history
            .push_back(std::mem::replace(&mut self.frame, next.frame));
    }
}
#[derive(Clone, Default)]
pub(super) struct Contacts {
    points: Points,
    origin: Option<Origin>,
    down: i64,
}
impl Contacts {
    pub fn len(&self) -> usize {
        self.points.len()
    }
    pub fn observe(
        &mut self,
        action: i32,
        o: Observation,
        now: i64,
    ) -> Result<Option<Motion>, String> {
        if !(0..=3).contains(&action)
            || !o.x.is_finite()
            || !o.y.is_finite()
            || !o.pressure.is_finite()
            || !(0.0..=1.0).contains(&o.pressure)
        {
            return Err("invalid native contact event".into());
        }
        if self.origin.is_some_and(|v| v != o.source) {
            return Ok(None);
        }
        let prev = self.points.iter().position(|p| p.raw == o.finger);
        let (i, ndk) = match action {
            0 if prev.is_none() && self.len() < MAX_POINTS => {
                let i = self.len();
                let id = (0..MAX_POINTS as i32)
                    .find(|v| !self.points.iter().any(|p| p.id == *v))
                    .ok_or("no free Android pointer ID")?;
                if i == 0 {
                    self.origin = Some(o.source);
                    self.down = now
                }
                self.points.push(Point {
                    raw: o.finger,
                    id,
                    x: o.x,
                    y: o.y,
                    pressure: o.pressure,
                });
                (i, if i == 0 { 0 } else { 5 | ((i as i32) << 8) })
            }
            1 | 2 if prev.is_some() => {
                let i = prev.unwrap();
                let p = &mut self.points[i];
                p.x = o.x;
                p.y = o.y;
                p.pressure = o.pressure;
                (
                    i,
                    if action == 2 {
                        2
                    } else if self.len() == 1 {
                        1
                    } else {
                        6 | ((i as i32) << 8)
                    },
                )
            }
            3 if !self.points.is_empty() => (0, 3),
            _ => return Ok(None),
        };
        let result = Motion {
            action: ndk,
            down: self.down,
            frame: Frame {
                points: self.points,
                time: now,
            },
            history: VecDeque::new(),
        };
        if action == 1 {
            self.points.remove(i);
        } else if action == 3 {
            self.points.clear()
        }
        if self.points.is_empty() {
            self.origin = None
        }
        Ok(Some(result))
    }
    pub fn contains(&self, origin: Origin, finger: i64) -> bool {
        self.origin == Some(origin) && self.points.iter().any(|p| p.raw == finger)
    }
    pub fn cancel(&mut self, now: i64) -> Option<Motion> {
        if self.len() == 0 {
            return None;
        }
        let result = Motion {
            action: 3,
            down: self.down,
            frame: Frame {
                points: std::mem::take(&mut self.points),
                time: now,
            },
            history: VecDeque::new(),
        };
        self.origin = None;
        Some(result)
    }
}
impl Frame {
    pub fn point(&self, ix: u64) -> Result<Point, String> {
        self.points
            .get(usize::try_from(ix).map_err(|_| "invalid pointer index")?)
            .copied()
            .ok_or_else(|| "invalid Android pointer index".into())
    }
}
impl Point {
    pub fn axis(self, axis: i32) -> f32 {
        match axis {
            0 => self.x,
            1 => self.y,
            2 => self.pressure,
            _ => 0.0,
        }
    }
}
