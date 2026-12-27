//! The desktop pointer is exposed as one touchscreen contact.
#[derive(Clone, Copy, Default)]
pub struct Event {
    pub action: i32,
    pub x: f32,
    pub y: f32,
    pub time: i64,
}
use super::input_device::{ID, TOUCHSCREEN};
impl Event {
    pub fn method(
        self,
        kind: u32,
        name: &str,
        sig: &str,
        arg: impl FnOnce() -> Result<u64, &'static str>,
    ) -> Result<u64, &'static str> {
        let bits = match (kind, name, sig) {
            (1, "getAction", "()I") => self.action as u32 as u64,
            (1, "getActionMasked", "()I") => (self.action & 255) as u64,
            (1, "getDeviceId", "()I") => ID.into(),
            (1, "getPointerCount", "()I") => 1,
            (1, "getSource", "()I") => TOUCHSCREEN.into(),
            (1, "getToolType", "(I)I") => 1,
            (2, "getEventTime" | "getDownTime", "()J") => self.time as u64,
            (3, "isFromSource", "(I)Z") => {
                let mask = arg()? as u32;
                u64::from((TOUCHSCREEN & mask) == mask)
            }
            (3, "isTouchEvent", "()Z") => u64::from(matches!(self.action & 255, 0..=6)),
            (3, "isHoverEvent", "()Z") => u64::from(matches!(self.action & 255, 7 | 9 | 10)),
            (3, "isTargetFromSource", _) => 1,
            (5, "getX" | "getRawX", "()F" | "(I)F") => self.x.to_bits().into(),
            (5, "getY" | "getRawY", "()F" | "(I)F") => self.y.to_bits().into(),
            (
                5,
                "getPressure" | "getSize" | "getTouchMajor" | "getToolMajor" | "getXPrecision"
                | "getYPrecision",
                "()F" | "(I)F",
            ) => 1f32.to_bits().into(),
            _ => 0,
        };
        Ok(bits)
    }
}
#[test]
fn distinguishes_index_bits_and_hover() {
    let event = Event {
        action: 0x105,
        ..Event::default()
    };
    let no_args = || Err("unexpected argument");
    assert_eq!(event.method(1, "getAction", "()I", no_args), Ok(0x105));
    assert_eq!(event.method(1, "getActionMasked", "()I", no_args), Ok(5));
    assert_eq!(event.method(3, "isHoverEvent", "()Z", no_args), Ok(0));
    assert_eq!(
        event.method(3, "isFromSource", "(I)Z", || Ok(0x2002)),
        Ok(0)
    );
    assert!(event.method(3, "isFromSource", "(I)Z", no_args).is_err());
    let hover = Event { action: 7, ..event };
    assert_eq!(hover.method(3, "isHoverEvent", "()Z", no_args), Ok(1));
    assert_eq!(hover.method(3, "isTouchEvent", "()Z", no_args), Ok(0));
}
