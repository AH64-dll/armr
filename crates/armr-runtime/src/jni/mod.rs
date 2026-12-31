//! Android framework fields, dispatched by the declaring class of the field ID.
mod activity_info;
pub mod alias;
pub mod arrays;
pub(crate) mod assets;
mod attachment;
mod audio_device_info;
mod audio_manager;
pub(crate) mod audio_track;
pub(crate) mod boolean_call;
mod broadcasts;
mod build;
mod build_version;
mod bundle;
mod call_target;
mod configuration;
mod context;
mod context_dir;
pub(crate) mod direct;
mod display_metrics;
mod environment;
mod file_constructor;
mod file_mutation;
mod file_path;
mod file_query;
mod frame;
pub(crate) mod instance_field;
pub(crate) mod integer_call;
mod intent;
pub(crate) mod intent_data;
mod intent_filter;
mod layout_params;
pub mod locals;
mod media_router;
pub(crate) mod nonvirtual_call;
pub(crate) mod object_call;
mod offline_privacy;
mod package_manager;
pub mod policy;
mod primitive;
pub mod reference;
pub(crate) mod stateful;
pub(crate) mod static_field;
pub(crate) mod static_float;
pub(crate) mod static_object_call;
pub(crate) mod static_scalar;
pub(crate) mod static_void;
mod surface;
pub mod table;
pub(crate) mod value_geometry;
mod view;
pub(crate) mod void_call;
pub(crate) mod wide_call;
mod window;
pub fn integer(class: &str, name: &str) -> Option<i32> {
    match reference::normalize(class) {
        "android/os/Build$VERSION" => build_version::integer(name),
        "android/content/Context" => context::integer(name),
        "android/view/View" => view::integer(name),
        "android/content/pm/ActivityInfo" => activity_info::integer(name),
        "android/view/WindowManager$LayoutParams" => layout_params::integer(name),
        "android/content/res/Configuration" => configuration::integer(name),
        "android/view/Surface" => surface::integer(name),
        "android/view/Window" => window::integer(name),
        "android/media/AudioManager" => audio_manager::integer(name),
        "android/media/AudioDeviceInfo" => audio_device_info::integer(name),
        "android/content/pm/PackageManager" => package_manager::integer(name),
        "android/media/MediaRouter" => media_router::integer(name),
        _ => None,
    }
}
pub fn string(class: &str, name: &str) -> Option<String> {
    match reference::normalize(class) {
        "android/os/Build$VERSION" => build_version::string(name),
        "android/content/Context" => context::string(name),
        "android/media/AudioManager" => audio_manager::string(name),
        "android/content/pm/PackageManager" => package_manager::string(name),
        "android/os/Build" => build::string(name),
        "android/os/Environment" => environment::string(name),
        "android/content/Intent" => intent::string(name),
        "android/provider/Settings$Global"
        | "android/provider/Settings$System"
        | "android/provider/Settings$Secure" => Some(name.to_ascii_lowercase()),
        _ => None,
    }
}

pub fn scalar(class: &str, name: &str, signature: &str) -> Option<u32> {
    match reference::normalize(class) {
        "android/util/DisplayMetrics" => display_metrics::field(name, signature),
        "android/media/AudioDeviceInfo" => audio_device_info::method(name, signature),
        class => offline_privacy::method(class, name, signature),
    }
}
pub fn lookup(class: &str, key: &str) -> Option<&'static str> {
    match reference::normalize(class) {
        "android/content/Context" => context::service(key),
        _ => None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fields_are_class_scoped() {
        assert_eq!(integer("android/os/Build$VERSION", "SDK_INT"), Some(35));
        assert_eq!(integer("android/os/Build", "SDK_INT"), None);
        assert_eq!(
            integer(
                "android/content/pm/ActivityInfo",
                "SCREEN_ORIENTATION_UNSPECIFIED"
            ),
            Some(-1)
        );
        assert_eq!(
            integer(
                "android/view/WindowManager$LayoutParams",
                "FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS"
            ),
            Some(i32::MIN)
        );
        assert_eq!(
            integer("android/media/AudioManager", "GET_DEVICES_INPUTS"),
            Some(1)
        );
        assert_eq!(
            integer("android/media/AudioDeviceInfo", "TYPE_WIRED_HEADSET"),
            Some(3)
        );
    }
    #[test]
    fn service_tokens_and_settings() {
        for (class, name, expected) in [
            ("android/content/Context", "TELEPHONY_SERVICE", "phone"),
            ("android/content/Context", "SENSOR_SERVICE", "sensor"),
            (
                "android/content/Intent",
                "ACTION_BATTERY_CHANGED",
                "android.intent.action.BATTERY_CHANGED",
            ),
            (
                "android/provider/Settings$Secure",
                "ANDROID_ID",
                "android_id",
            ),
        ] {
            assert_eq!(string(class, name).as_deref(), Some(expected));
        }
        assert_eq!(string("android/content/Context", "_SERVICE"), None);
        assert_eq!(string("android/content/Intent", "ACTION_"), None);
    }
}

#[test]
fn framework_method_results_match_fields() {
    let context = "android/content/Context";
    let phone = string(context, "TELEPHONY_SERVICE").unwrap();
    assert_eq!(
        lookup(context, &phone),
        Some("Landroid/telephony/TelephonyManager;")
    );
    assert_eq!(lookup(context, "location"), None);
    let manager = "android/media/AudioManager";
    let key = string(manager, "PROPERTY_OUTPUT_SAMPLE_RATE").unwrap();
    assert_eq!(lookup(manager, &key), None); // Static lookup cannot know a real output device.
    extern "C" fn measured(which: u32) -> u32 {
        if which == 0 {
            44100
        } else {
            0
        }
    }
    assert_eq!(
        audio_manager::property(&key, Some(measured)).as_deref(),
        Some("44100")
    );
    assert_eq!(audio_manager::property(&key, None), None);
    let info = "android/media/AudioDeviceInfo";
    assert_eq!(scalar(info, "isSink", "()Z"), Some(1));
    assert_eq!(scalar(info, "getType", "()I"), Some(0));
    assert_eq!(scalar(info, "getType", "()Z"), None);
    assert_eq!(
        scalar("android/util/DisplayMetrics", "density", "F"),
        Some(1_f32.to_bits())
    );
}
pub mod desktop;
pub(crate) mod dex_types;
pub mod dispatch;
pub mod handles;
mod input_device;
mod java_string;
pub mod members;
pub(crate) mod monitors;
pub mod motion_event;
pub mod natives;
mod numbers;
pub mod objects;
mod package_flags;
pub(crate) mod package_info;
mod package_permissions;
pub mod payload;
mod preferences;
pub(crate) mod resources;
pub mod storage;
pub mod string_builder;
pub mod strings;
mod uri;

pub(crate) mod hierarchy;

/// Declared Android compatibility SDK, not a device certification.
pub(crate) fn compatibility_sdk() -> i32 {
    build_version::integer("SDK_INT").expect("SDK contract")
}
