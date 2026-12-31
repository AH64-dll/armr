//! Nominal legacy compatibility API profile, not an installed Android OS.
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "SDK_INT" => crate::properties::COMPAT_API_LEVEL,
        "PREVIEW_SDK_INT" => 0,
        _ => return None,
    })
}
pub(super) fn string(name: &str) -> Option<String> {
    Some(
        match name {
            "RELEASE" => crate::properties::COMPAT_RELEASE,
            "INCREMENTAL" => "ARMR",
            "CODENAME" => "REL",
            _ => return None,
        }
        .to_owned(),
    )
}
