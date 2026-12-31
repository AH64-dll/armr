//! android/media/AudioManager
pub(super) fn integer(name: &str) -> Option<i32> {
    Some(match name {
        "STREAM_VOICE_CALL" => 0,
        "STREAM_SYSTEM" => 1,
        "STREAM_RING" => 2,
        "STREAM_MUSIC" => 3,
        "STREAM_ALARM" => 4,
        "STREAM_NOTIFICATION" => 5,
        "STREAM_DTMF" => 8,
        "NUM_STREAMS" => 5,
        "MODE_INVALID" => -2,
        "MODE_CURRENT" => -1,
        "MODE_NORMAL" => 0,
        "MODE_RINGTONE" => 1,
        "MODE_IN_CALL" => 2,
        "MODE_IN_COMMUNICATION" => 3,
        "MODE_CALL_SCREENING" => 4,
        "GET_DEVICES_OUTPUTS" => 2,
        "GET_DEVICES_INPUTS" => 1,
        "GET_DEVICES_ALL" => 3,
        "ADJUST_LOWER" => -1,
        "ADJUST_SAME" => 0,
        "ADJUST_RAISE" => 1,
        "ADJUST_MUTE" => -100,
        "ADJUST_UNMUTE" => 100,
        "ADJUST_TOGGLE_MUTE" => 101,
        "AUDIOFOCUS_GAIN" => 1,
        "AUDIOFOCUS_LOSS" => -1,
        "AUDIOFOCUS_LOSS_TRANSIENT" => -2,
        "AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK" => -3,
        "AUDIOFOCUS_GAIN_TRANSIENT" => 2,
        "AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK" => 3,
        "AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE" => 4,
        "AUDIOFOCUS_REQUEST_FAILED" => 0,
        "AUDIOFOCUS_REQUEST_GRANTED" => 1,
        "AUDIOFOCUS_REQUEST_DELAYED" => 2,
        "FLAG_SHOW_UI" => 1,
        "FLAG_ALLOW_RINGER_MODES" => 2,
        "FLAG_PLAY_SOUND" => 4,
        "FLAG_REMOVE_SOUND_AND_VIBRATE" => 8,
        "FLAG_VIBRATE" => 16,
        "FLAG_FIXED_VOLUME" => 32,
        "FLAG_BLUETOOTH_ABS_VOLUME" => 64,
        "FLAG_SHOW_SILENT_HINT" => 128,
        "FLAG_HDMI_SYSTEM_AUDIO_VOLUME" => 0x100,
        "FLAG_ACTIVE_MEDIA_ONLY" => 0x200,
        "FLAG_SHOW_UI_WARNINGS" => 0x400,
        "FLAG_SHOW_VIBRATE_HINT" => 0x800,
        "RINGER_MODE_SILENT" => 0,
        "RINGER_MODE_VIBRATE" => 1,
        "RINGER_MODE_NORMAL" => 2,
        "VIBRATE_TYPE_NOTIFICATION" => 1,
        "VIBRATE_TYPE_RINGER" => 0,
        "VIBRATE_SETTING_ON" => 1,
        "VIBRATE_SETTING_OFF" => 0,
        "VIBRATE_SETTING_ONLY_SILENT" => 2,
        "FX_KEY_CLICK" => 0,
        "FX_FOCUS_NAVIGATION_UP" => 2,
        "FX_FOCUS_NAVIGATION_DOWN" => 4,
        "FX_FOCUS_NAVIGATION_LEFT" => 1,
        "FX_FOCUS_NAVIGATION_RIGHT" => 3,
        "FX_KEYPRESS_STANDARD" => 5,
        "FX_KEYPRESS_SPACEBAR" => 6,
        "FX_KEYPRESS_DELETE" => 7,
        "FX_KEYPRESS_RETURN" => 8,
        _ => return None,
    })
}
pub(super) fn string(name: &str) -> Option<String> {
    Some(
        match name {
            "PROPERTY_OUTPUT_SAMPLE_RATE" => "android.media.property.OUTPUT_SAMPLE_RATE",
            "PROPERTY_OUTPUT_FRAMES_PER_BUFFER" => {
                "android.media.property.OUTPUT_FRAMES_PER_BUFFER"
            }
            _ => return None,
        }
        .to_owned(),
    )
}

pub(super) fn property(key: &str, query: Option<extern "C" fn(u32) -> u32>) -> Option<String> {
    let kind = match key {
        "android.media.property.OUTPUT_SAMPLE_RATE" => 0,
        "android.media.property.OUTPUT_FRAMES_PER_BUFFER" => 1,
        _ => return None,
    };
    let value = (query?)(kind);
    (value != 0).then(|| value.to_string())
}
