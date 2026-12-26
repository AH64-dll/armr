//! android/os/Build
pub(super) fn string(name: &str) -> Option<String> {
    Some(
        match name {
            "MANUFACTURER" => "Google",
            "BRAND" => "google",
            "MODEL" => "Pixel 6",
            "DEVICE" => "oriole",
            "PRODUCT" => "oriole",
            "HARDWARE" => "oriole",
            "BOARD" => "oriole",
            "BOOTLOADER" => "slider",
            "RADIO" => "unknown",
            "SERIAL" => "unknown",
            "HOST" => "android-build",
            "USER" => "android-build",
            "ID" => "AP3A.240805.005",
            "DISPLAY" => "AP3A.240805.005",
            "TYPE" => "user",
            "TAGS" => "release-keys",
            "FINGERPRINT" => "google/oriole/oriole:15/AP3A.240805.005/12345678:user/release-keys",
            _ => return None,
        }
        .to_owned(),
    )
}
