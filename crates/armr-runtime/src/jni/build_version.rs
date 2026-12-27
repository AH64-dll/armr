//! android/os/Build$VERSION
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "SDK_INT" => 35,
        "PREVIEW_SDK_INT" => 0,
        _ => return None,
    })
}
pub(super) fn string(name: &str) -> Option<String> {
    Some(
        match name {
            "RELEASE" => "15",
            "INCREMENTAL" => "AP3A.240805.005",
            "CODENAME" => "REL",
            _ => return None,
        }
        .to_owned(),
    )
}
