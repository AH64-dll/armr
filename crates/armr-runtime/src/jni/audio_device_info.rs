//! android/media/AudioDeviceInfo
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "TYPE_UNKNOWN" => 0,
        "TYPE_BUILTIN_EARPIECE" => 1,
        "TYPE_BUILTIN_SPEAKER" => 2,
        "TYPE_WIRED_HEADPHONES" => 4,
        "TYPE_WIRED_HEADSET" => 3,
        "TYPE_LINE_ANALOG" => 5,
        "TYPE_LINE_DIGITAL" => 6,
        "TYPE_BLUETOOTH_SCO" => 7,
        "TYPE_BLUETOOTH_A2DP" => 8,
        "TYPE_HDMI" => 9,
        "TYPE_HDMI_ARC" => 10,
        "TYPE_USB_DEVICE" => 11,
        "TYPE_USB_ACCESSORY" => 12,
        "TYPE_DOCK" => 13,
        "TYPE_FIXED_LATENCY" => 14,
        "TYPE_EXPORT" => 15,
        "TYPE_REMOTE_SUBMIX" => 25,
        "TYPE_BLE_HEADSET" => 26,
        "TYPE_BLE_SPEAKER" => 27,
        "TYPE_EARPHONE" => 21,
        "TYPE_BLE_BROADCAST" => 30,
        "FLAG_SYSTEM" => 1,
        "FLAG_VOICE" => 2,
        "FLAG_SONIFICATION" => 4,
        "FLAG_ACCESSIBILITY" => 8,
        "FLAG_NOTIFICATION" => 16,
        "TYPE_USB_HEADSET" => 22,
        "TYPE_BUILTIN_MIC" => 15,
        "TYPE_HDMI_EARC" => 29,
        _ => return None,
    })
}

pub(super) fn method(name: &str, signature: &str) -> Option<u32> {
    Some(match (signature, name) {
        ("()Z", "isSink") => 1,
        ("()Z", "isSource" | "isDirect") => 0,
        ("()I", "getType") => integer("TYPE_BUILTIN_SPEAKER")? as u32,
        ("()I", "getMaxSamplingRate") => 48000,
        ("()I", "getMinChannelCount") => 1,
        ("()I", "getMaxChannelCount") => 2,
        _ => return None,
    })
}
