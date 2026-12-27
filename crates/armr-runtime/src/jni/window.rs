//! android/view/Window
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "FEATURE_NO_TITLE" => 7,
        "FEATURE_PROGRESS" => 2,
        "FEATURE_OPTIONS_PANEL" => 0,
        "FEATURE_CONTEXT_MENU" => 6,
        _ => return None,
    })
}
