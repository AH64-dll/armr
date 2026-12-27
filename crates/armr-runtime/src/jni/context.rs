//! android/content/Context
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "MODE_PRIVATE" => 0,
        _ => return None,
    })
}
pub(super) fn string(name: &str) -> Option<String> {
    Some(
        match name {
            "TELEPHONY_SERVICE" => "phone",
            "WIFI_P2P_SERVICE" => "wifip2p",
            "WIFI_AWARE_SERVICE" => "wifiaware",
            "UI_MODE_SERVICE" => "uimode",
            "TEXT_SERVICES_MANAGER_SERVICE" => "textservices",
            "NETWORK_STATS_SERVICE" => "netstats",
            "JOB_SCHEDULER_SERVICE" => "jobscheduler",
            "MEDIA_PROJECTION_SERVICE" => "media_projection",
            "MEDIA_ROUTER_SERVICE" => "media_router",
            "FINGERPRINT_SERVICE" => "fingerprint",
            "HARDWARE_PROPERTIES_SERVICE" => "hardware_properties",
            "SYSTEM_HEALTH_SERVICE" => "systemhealth",
            "INPUT_METHOD_SERVICE" => "input_method",
            "LAYOUT_INFLATER_SERVICE" => "layout_inflater",
            "POWER_SERVICE" => "power",
            "CLIPBOARD_SERVICE" => "clipboard",
            _ => {
                let key = name.strip_suffix("_SERVICE")?;
                return (!key.is_empty()).then(|| key.to_ascii_lowercase());
            }
        }
        .to_owned(),
    )
}

/// Unknown services, including location, have no host implementation.
pub(super) fn service(name: &str) -> Option<&'static str> {
    Some(match name {
        "audio" => "Landroid/media/AudioManager;",
        "vibrator" => "Landroid/os/Vibrator;",
        "window" => "Landroid/view/WindowManager;",
        "activity" => "Landroid/app/ActivityManager;",
        "connectivity" => "Landroid/net/ConnectivityManager;",
        "input_method" => "Landroid/view/inputmethod/InputMethodManager;",
        "power" => "Landroid/os/PowerManager;",
        "alarm" => "Landroid/app/AlarmManager;",
        "notification" => "Landroid/app/NotificationManager;",
        "sensor" => "Landroid/hardware/SensorManager;",
        "storage" => "Landroid/os/storage/StorageManager;",
        "telephony" | "phone" => "Landroid/telephony/TelephonyManager;",
        "keyguard" => "Landroid/app/KeyguardManager;",
        "uimode" => "Landroid/app/UiModeManager;",
        "layout_inflater" => "Landroid/view/LayoutInflater;",
        "clipboard" => "Landroid/content/ClipboardManager;",
        "accessibility" => "Landroid/view/accessibility/AccessibilityManager;",
        "display" => "Landroid/hardware/display/DisplayManager;",
        "download" => "Landroid/app/DownloadManager;",
        "search" => "Landroid/app/SearchManager;",
        "wifi" => "Landroid/net/wifi/WifiManager;",
        "battery" => "Landroid/os/BatteryManager;",
        "nfc" => "Landroid/nfc/NfcManager;",
        "device_policy" => "Landroid/app/admin/DevicePolicyManager;",
        "usagestats" => "Landroid/app/usage/UsageStatsManager;",
        "appops" => "Landroid/app/AppOpsManager;",
        "account" => "Landroid/accounts/AccountManager;",
        "jobscheduler" => "Landroid/app/job/JobScheduler;",
        "media_session" => "Landroid/media/session/MediaSessionManager;",
        "media_router" => "Landroid/media/MediaRouter;",
        _ => return None,
    })
}
