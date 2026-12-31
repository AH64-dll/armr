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
        ("()I", "getType") => integer("TYPE_UNKNOWN")? as u32, // host API supplies no trustworthy Android physical route type
        ("()I", "getMaxSamplingRate") => 48000,
        ("()I", "getMinChannelCount") => 1,
        ("()I", "getMaxChannelCount") => 2,
        _ => return None,
    })
}

// A snapshot of the single represented host output endpoint, not a guess at
// connected physical speakers, microphones, or all supported device rates.
use super::{
    arrays::Memory,
    dispatch::{Call, Reply},
    handles::LOCAL_OBJECT,
    objects::Element,
    reference::local_object,
    stateful::Session,
};
const INFO: &str = "Landroid/media/AudioDeviceInfo;";
const ARRAY: &str = "[Landroid/media/AudioDeviceInfo;";
const OOM: Reply = Reply::Throw(
    "java/lang/OutOfMemoryError",
    "Could not allocate audio endpoint snapshot",
);
fn forget_unpublished<M: Memory>(s: &mut Session<'_, M>, h: u64) {
    s.locals.forget(h);
    if s.store.handles.remove(LOCAL_OBJECT, h, false) {
        s.store.reclaim(h);
        let _ = s.heap.write().release(h, false);
    }
}
pub(super) fn list<M: Memory>(s: &mut Session<'_, M>, flags: u32) -> Reply {
    // Like Android's checkFlags: only ROLE_SINK with GET_DEVICES_OUTPUTS.
    // Output property 0 is read from real CPAL config or an active stream.
    // It returns 0 if disabled, missing or unavailable, without opening audio.
    let rate = if flags & 2 != 0 {
        s.store.audio_tracks.output_property.map_or(0, |q| q(0))
    } else {
        0
    };
    let Some(arr) = local_object(s.store, s.locals, s.heap, s.thread, s.method, ARRAY) else {
        return OOM;
    };
    let info = if rate != 0 {
        let Some(h) = local_object(s.store, s.locals, s.heap, s.thread, s.method, INFO) else {
            forget_unpublished(s, arr);
            return OOM;
        };
        if !s.store.write(h, 0, &rate.to_le_bytes()) {
            forget_unpublished(s, h);
            forget_unpublished(s, arr);
            return OOM;
        }
        Some(h)
    } else {
        None
    };
    let initial = info.map(|identity| Element {
        class: false,
        identity,
        method: s.method,
        ty: INFO.into(),
        value: rate.to_le_bytes().to_vec(),
    });
    if !s
        .arrays
        .objects
        .create(arr, ARRAY, usize::from(info.is_some()), initial)
    {
        if let Some(h) = info {
            forget_unpublished(s, h);
        }
        forget_unpublished(s, arr);
        return OOM;
    }
    if let Some(h) = info {
        // Same pin/lifetime policy as DropLocalRef. The array holds this
        // identity, and the guest may subsequently take independent aliases.
        s.store.handles.remove(LOCAL_OBJECT, h, true);
        s.locals.forget(h);
    }
    Reply::Bits(arr)
}
pub(super) fn rates(c: &Call<'_>) -> Result<Reply, &'static str> {
    let id = c.object(c.receiver)?.identity;
    let Ok(bytes) = <&[u8; 4]>::try_from(c.store.text(id)) else {
        return Ok(Reply::Throw(
            "java/lang/UnsupportedOperationException",
            "No measured audio endpoint snapshot",
        ));
    };
    let rate = u32::from_le_bytes(*bytes);
    Ok(Reply::IntArray(vec![rate]))
}
