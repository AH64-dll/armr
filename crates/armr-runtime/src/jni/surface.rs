//! android/view/Surface
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "ROTATION_0" => 0,
        "ROTATION_90" => 1,
        "ROTATION_180" => 2,
        "ROTATION_270" => 3,
        _ => return None,
    })
}
