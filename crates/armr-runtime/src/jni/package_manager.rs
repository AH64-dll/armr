//! android/content/pm/PackageManager
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "PERMISSION_GRANTED" => 0,
        "PERMISSION_DENIED" => -1,
        "GET_META_DATA" => 128,
        "GET_SHARED_LIBRARY_FILES" => 0x400,
        "GET_PROVIDERS" => 8,
        "GET_RECEIVERS" => 2,
        "GET_SERVICES" => 4,
        "GET_ACTIVITIES" => 1,
        "GET_PERMISSIONS" => 0x1000,
        "SIGNATURE_MATCH" => 0,
        "SIGNATURE_NEITHER_SIGNED" => 1,
        "SIGNATURE_FIRST_NOT_SIGNED" => -1,
        "SIGNATURE_NO_MATCH" => -3,
        "SIGNATURE_UNKNOWN_PACKAGE" => -4,
        "SIGNATURE_SECOND_NOT_SIGNED" => -2,
        _ => return None,
    })
}
pub(super) fn string(name: &str) -> Option<String> {
    Some(
        match name {
            "FEATURE_AUDIO_LOW_LATENCY" => "android.hardware.audio.low_latency",
            "FEATURE_AUDIO_OUTPUT" => "android.hardware.audio.output",
            "FEATURE_AUDIO_PRO" => "android.hardware.audio.pro",
            "FEATURE_MICROPHONE" => "android.hardware.microphone",
            "FEATURE_BLUETOOTH" => "android.hardware.bluetooth",
            "FEATURE_BLUETOOTH_LE" => "android.hardware.bluetooth_le",
            "FEATURE_CAMERA" => "android.hardware.camera",
            "FEATURE_CAMERA_AUTOFOCUS" => "android.hardware.camera.autofocus",
            "FEATURE_CAMERA_FLASH" => "android.hardware.camera.flash",
            "FEATURE_CAMERA_FRONT" => "android.hardware.camera.front",
            "FEATURE_FAKETOUCH" => "android.hardware.faketouch",
            "FEATURE_GAMEPAD" => "android.hardware.gamepad",
            "FEATURE_LEANBACK" => "android.software.leanback",
            "FEATURE_LOCATION" => "android.hardware.location",
            "FEATURE_LOCATION_GPS" => "android.hardware.location.gps",
            "FEATURE_LOCATION_NETWORK" => "android.hardware.location.network",
            "FEATURE_NFC" => "android.hardware.nfc",
            "FEATURE_OPENGLES_ES20" => "android.hardware.opengles.aep",
            "FEATURE_SCREEN_LANDSCAPE" => "android.hardware.screen.landscape",
            "FEATURE_SCREEN_PORTRAIT" => "android.hardware.screen.portrait",
            "FEATURE_SENSOR_ACCELEROMETER" => "android.hardware.sensor.accelerometer",
            "FEATURE_SENSOR_COMPASS" => "android.hardware.sensor.compass",
            "FEATURE_SENSOR_GYROSCOPE" => "android.hardware.sensor.gyroscope",
            "FEATURE_SENSOR_LIGHT" => "android.hardware.sensor.light",
            "FEATURE_SENSOR_PROXIMITY" => "android.hardware.sensor.proximity",
            "FEATURE_TOUCHSCREEN" => "android.hardware.touchscreen",
            "FEATURE_TOUCHSCREEN_MULTITOUCH" => "android.hardware.touchscreen.multitouch",
            "FEATURE_TOUCHSCREEN_MULTITOUCH_DISTINCT" => {
                "android.hardware.touchscreen.multitouch.distinct"
            }
            "FEATURE_TOUCHSCREEN_MULTITOUCH_JAZZHANDS" => {
                "android.hardware.touchscreen.multitouch.jazzhand"
            }
            "FEATURE_VULKAN_HARDWARE_LEVEL" => "android.hardware.vulkan.level",
            "FEATURE_VULKAN_HARDWARE_VERSION" => "android.hardware.vulkan.version",
            "FEATURE_VULKAN_HARDWARE_COMPUTE" => "android.hardware.vulkan.compute",
            "FEATURE_WIFI" => "android.hardware.wifi",
            "FEATURE_WIFI_AWARE" => "android.hardware.wifi.aware",
            "FEATURE_WIFI_DIRECT" => "android.hardware.wifi.direct",
            "FEATURE_TELEPHONY" => "android.hardware.telephony",
            "FEATURE_USB_ACCESSORY" => "android.hardware.usb.accessory",
            "FEATURE_USB_HOST" => "android.hardware.usb.host",
            "FEATURE_WEBVIEW" => "android.software.webview",
            "FEATURE_LOW_RAM" => "android.hardware.ram.low",
            _ => return None,
        }
        .to_owned(),
    )
}
