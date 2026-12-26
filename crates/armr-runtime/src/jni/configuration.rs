//! android/content/res/Configuration
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "ORIENTATION_UNDEFINED" => 0,
        "ORIENTATION_PORTRAIT" => 1,
        "ORIENTATION_LANDSCAPE" => 2,
        "ORIENTATION_SQUARE" => 3,
        "SCREENLAYOUT_SIZE_UNDEFINED" => 0,
        "SCREENLAYOUT_SIZE_SMALL" => 1,
        "SCREENLAYOUT_SIZE_NORMAL" => 2,
        "SCREENLAYOUT_SIZE_LARGE" => 3,
        "SCREENLAYOUT_SIZE_XLARGE" => 4,
        "SCREENLAYOUT_LONG_NO" => 16,
        "SCREENLAYOUT_LONG_YES" => 32,
        "SCREENLAYOUT_ROUND_NO" => 0x100,
        "SCREENLAYOUT_ROUND_YES" => 0x200,
        "UI_MODE_NIGHT_NO" => 16,
        "UI_MODE_NIGHT_YES" => 32,
        _ => return None,
    })
}
