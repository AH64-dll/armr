//! The compatibility surface advertises one touchscreen. Device and range
//! objects carry the selected ID or axis in their shared Java payload.
use super::{dispatch::Reply, display_metrics};
pub const ID: u32 = 1;
pub const TOUCHSCREEN: u32 = 0x1002;
pub const DEVICE: &str = "android/view/InputDevice";
pub const RANGE: &str = "android/view/InputDevice$MotionRange";

pub fn lookup(id: u32) -> Reply {
    if id == ID {
        Reply::Object(DEVICE, id.to_string().into_bytes())
    } else {
        Reply::Bits(0)
    }
}
pub fn device(
    kind: u32,
    name: &str,
    sig: &str,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Result<Reply, &'static str> {
    use Reply::*;
    Ok(match (kind, name, sig) {
        (0, "getName" | "getDescriptor", "()Ljava/lang/String;") => {
            String(b"ARMR Touchscreen".to_vec())
        }
        (
            0,
            "getMotionRange",
            "(I)Landroid/view/InputDevice$MotionRange;"
            | "(II)Landroid/view/InputDevice$MotionRange;",
        ) => {
            let axis = arg(0)? as u32;
            if axis > 1 || (sig.starts_with("(II)") && arg(1)? as u32 != TOUCHSCREEN) {
                Bits(0)
            } else {
                Object(RANGE, axis.to_string().into_bytes())
            }
        }
        (1, "getId", "()I") => Bits(ID.into()),
        (1, "getSources", "()I") => Bits(TOUCHSCREEN.into()),
        (3, "isEnabled", "()Z") => Bits(1),
        (3, "supportsSource", "(I)Z") => {
            let mask = arg(0)? as u32;
            Bits(u64::from((TOUCHSCREEN & mask) == mask))
        }
        (1, _, "()I") | (3, _, "()Z") => Bits(0),
        _ => Unmatched,
    })
}
pub fn range(axis: &[u8], kind: u32, name: &str, sig: &str) -> Result<Reply, &'static str> {
    let (index, extent) = match axis {
        b"0" => (0, display_metrics::WIDTH),
        b"1" => (1, display_metrics::HEIGHT),
        _ => return Err("invalid MotionRange axis"),
    };
    Ok(match (kind, name, sig) {
        (1, "getAxis", "()I") => Reply::Bits(index),
        (1, "getSource", "()I") => Reply::Bits(TOUCHSCREEN.into()),
        (5, "getMax" | "getRange", "()F") => Reply::Bits((extent as f32).to_bits().into()),
        (5, "getMin", "()F") => Reply::Bits(0),
        _ => Reply::Unmatched,
    })
}
#[test]
fn only_advertised_ids_and_axes_are_available() {
    assert!(matches!(lookup(0), Reply::Bits(0)));
    assert!(matches!(lookup(ID), Reply::Object(DEVICE, _)));
    let sig = "(II)Landroid/view/InputDevice$MotionRange;";
    for (axis, source) in [(1, 0x2002), (2, TOUCHSCREEN)] {
        assert!(matches!(
            device(0, "getMotionRange", sig, |n| Ok([axis, source as u64][n])),
            Ok(Reply::Bits(0))
        ));
    }
    assert!(range(b"2", 1, "getAxis", "()I").is_err());
    assert!(device(3, "supportsSource", "(I)Z", |_| Err("unreadable")).is_err());
}
