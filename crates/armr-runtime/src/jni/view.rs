//! android/view/View
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "SYSTEM_UI_FLAG_LOW_PROFILE" => 1,
        "SYSTEM_UI_FLAG_HIDE_NAVIGATION" => 2,
        "SYSTEM_UI_FLAG_FULLSCREEN" => 4,
        "SYSTEM_UI_FLAG_LAYOUT_STABLE" => 0x100,
        "SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION" => 0x200,
        "SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN" => 0x400,
        "SYSTEM_UI_FLAG_IMMERSIVE" => 0x800,
        "SYSTEM_UI_FLAG_IMMERSIVE_STICKY" => 0x1000,
        "SYSTEM_UI_FLAG_VISIBLE" => 0,
        "SYSTEM_UI_LAYOUT_FLAGS" => 0x600,
        "KEEP_SCREEN_ON" => 128,
        "STATUS_BAR_VISIBLE" => 0,
        "STATUS_BAR_HIDDEN" => 1,
        "FOCUSABLE" => 1,
        "NOT_FOCUSABLE" => 0,
        "OVERSCROLL_MODE" => 1,
        _ => return None,
    })
}
