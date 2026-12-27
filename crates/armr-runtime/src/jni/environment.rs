//! android/os/Environment
pub(super) fn string(name: &str) -> Option<String> {
    Some(
        match name {
            "MEDIA_MOUNTED" => "mounted",
            _ => return None,
        }
        .to_owned(),
    )
}
