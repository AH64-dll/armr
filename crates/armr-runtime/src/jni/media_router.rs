//! android/media/MediaRouter
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "ROUTE_TYPE_LIVE_AUDIO" => 1,
        "ROUTE_TYPE_LIVE_VIDEO" => 2,
        "ROUTE_TYPE_USER" => 0x800000,
        "ROUTE_TYPE_REMOTE_DISPLAY" => 4,
        "CALLBACK_FLAG_PASSIVE_DISCOVERY" => 8,
        "CALLBACK_FLAG_REQUEST_DISCOVERY" => 4,
        "CALLBACK_FLAG_FORCE_DISCOVERY" => 2,
        "CALLBACK_FLAG_PERFORM_ACTIVE_SCAN" => 1,
        "CALLBACK_FLAG_UNFILTERED_EVENTS" => 2,
        _ => return None,
    })
}
