//! Narrow actual native-profile Java AudioTrack PCM16 and float32 streaming. Java
//! identity and state are Rust-owned; the private host source is the same
//! real mixer/CPAL sink used by other native audio APIs.
use super::{
    call_target::owned_entry,
    dispatch::Reply,
    locals::{Exception, Locals},
    members::{Member, Members},
    payload::Store,
    reference,
    stateful::Session,
};
use crate::heap::Heap;
use armr_jni::abi::{method_signature, read_jvalues, read_varargs, ReadGuest};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
const AUDIO_TRACK: &str = "android/media/AudioTrack";
mod builder;
mod player;
pub(crate) const PLAYER: &str = "android/media/MediaPlayer";
pub(crate) use builder::is_class;
const STOPPED: i32 = 1;
const PAUSED: i32 = 2;
const PLAYING: i32 = 3;
const BAD_VALUE: i32 = -2;
const INVALID_OPERATION: i32 = -3;
const DEAD_OBJECT: i32 = -6;
const MAX_TRACKS: usize = 64;
const MAX_BYTES: usize = 1 << 20;
const MAX_WRITE_BYTES: usize = 64 << 10;
pub(crate) type OpenSource = unsafe extern "C" fn(u32, u32, u32) -> u64;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AudioApi {
    pub open: unsafe extern "C" fn(u32, u32, u32) -> u64,
    pub close: unsafe extern "C" fn(u64),
    pub write: unsafe extern "C" fn(u64, *const u8, usize, u32) -> i32,
    pub playing: unsafe extern "C" fn(u64, i32),
    pub clear: unsafe extern "C" fn(u64),
    pub position: unsafe extern "C" fn(u64) -> u64,
    pub lost: unsafe extern "C" fn(u64) -> i32,
    pub volume: unsafe extern "C" fn(u64, i32, i32) -> i32,
}
struct Source {
    handle: u64,
    api: AudioApi,
}
impl Drop for Source {
    fn drop(&mut self) {
        unsafe {
            (self.api.close)(self.handle);
        }
        if std::env::var_os("ARMR_AUDIO_TRACK_TRACE").is_some() {
            eprintln!("ARMR_AUDIOTRACK source=closed");
        }
    }
}
impl Source {
    fn lost(&self) -> bool {
        unsafe { (self.api.lost)(self.handle) != 0 }
    }
    fn position(&self) -> u64 {
        unsafe { (self.api.position)(self.handle) }
    }
    fn playing(&self, playing: bool) {
        unsafe {
            (self.api.playing)(self.handle, i32::from(playing));
        }
    }
    fn clear(&self) {
        unsafe {
            (self.api.clear)(self.handle);
        }
    }
    fn write(&self, bytes: &[u8], wait: u32) -> i32 {
        unsafe { (self.api.write)(self.handle, bytes.as_ptr(), bytes.len(), wait) }
    }
    fn volume(&self, millibels: i32, mute: bool) -> bool {
        unsafe { (self.api.volume)(self.handle, millibels, i32::from(mute)) != 0 }
    }
}
struct Track {
    format: Format,
    attributes: builder::Attributes,
    capacity: usize,
    state: i32,
    source: Option<Source>,
    base: u64,
    submitted: u64,
}
#[derive(Clone, Copy)]
struct Format {
    rate: u32,
    channels: u32,
    encoding: i32,
}
impl Format {
    fn new(rate: i32, channels: i32, encoding: i32) -> Option<Self> {
        if !(8000..=192000).contains(&rate) || !matches!(encoding, 2 | 4) {
            return None;
        }
        let channels = match channels {
            4 | 2 => 1,
            12 | 3 => 2,
            _ => return None,
        };
        Some(Self {
            rate: rate as u32,
            channels,
            encoding,
        })
    }
    fn frame_bytes(self) -> usize {
        self.channels as usize * if self.encoding == 4 { 4 } else { 2 }
    }
    fn minimum_frames(self) -> usize {
        (self.rate as usize * 80 / 1000).max(64)
    }
}
impl Track {
    fn new(
        format: Format,
        attributes: builder::Attributes,
        capacity: usize,
        api: Option<AudioApi>,
    ) -> Self {
        let source = api.and_then(|api| {
            let raw = unsafe { (api.open)(format.rate, format.channels, capacity as u32) };
            (raw != 0).then(|| Source { handle: raw, api })
        });
        let base = source.as_ref().map_or(0, Source::position);
        if std::env::var_os("ARMR_AUDIO_TRACK_TRACE").is_some() {
            eprintln!(
                "ARMR_AUDIOTRACK source={} rate={} channels={} capacity={}",
                if source.is_some() {
                    "opened"
                } else {
                    "unavailable"
                },
                format.rate,
                format.channels,
                capacity
            );
        }
        Self {
            format,
            attributes,
            capacity,
            state: STOPPED,
            source,
            base,
            submitted: 0,
        }
    }
    fn available(&self) -> bool {
        self.source.as_ref().is_some_and(|s| !s.lost())
    }
    fn played(&self) -> u64 {
        self.source
            .as_ref()
            .map_or(0, |s| s.position().saturating_sub(self.base))
            .min(self.submitted)
    }
    fn reset(&mut self) {
        if let Some(source) = &self.source {
            source.clear();
            self.base = source.position();
        }
        self.submitted = 0;
    }
}
#[derive(Default)]
pub(crate) struct Tracks {
    api: Option<AudioApi>,
    pub(crate) channel_gains: Option<unsafe extern "C" fn(u64, f32, f32) -> i32>,
    pub(crate) float_open: Option<OpenSource>,
    pub(crate) output_property: Option<extern "C" fn(u32) -> u32>,
    tracks: HashMap<u64, Track>,
    models: builder::Models,
    players: HashMap<u64, player::Player>,
    pub(crate) vorbis: Option<crate::files::audio_wave::DecoderApi>,
}
impl Tracks {
    // No reinterpretation as PCM16 if an older device adapter lacks float.
    fn output_api(&self, format: Format) -> Option<AudioApi> {
        let mut api = self.api?;
        if format.encoding == 4 {
            api.open = self.float_open?;
        }
        Some(api)
    }
    pub fn configure(&mut self, api: AudioApi) -> bool {
        if self.api.is_some() || !self.tracks.is_empty() {
            return false;
        }
        self.api = Some(api);
        true
    }
    pub fn discard(&mut self, id: u64) {
        self.tracks.remove(&id);
        self.players.remove(&id);
        self.models.discard(id);
    }
    pub fn clear(&mut self) {
        self.tracks.clear();
        self.players.clear();
        self.models.clear();
    }
}
fn exception(locals: &mut Locals, thread: u64, class: &str, message: &str) -> Option<u64> {
    locals.throw(
        thread,
        Exception {
            class: class.to_owned(),
            message: message.as_bytes().to_vec(),
            identity: 0,
        },
    );
    Some(0)
}
/// Exact historical AudioTrack constructor. The resource belongs to the
/// Java identity, not the caller's local reference. No fallback generic
/// object pretending to have an initialized audio device.
#[allow(clippy::too_many_arguments)]
pub(crate) fn construct(
    store: &mut Store,
    locals: &mut Locals,
    heap: &Heap,
    members: &Members,
    mem: &impl ReadGuest,
    thread: u64,
    class: u64,
    method: u64,
    args: u64,
    a_form: bool,
) -> Result<Option<u64>, &'static str> {
    let Some(m) = members.get(method) else {
        return Ok(None);
    };
    let ty = std::str::from_utf8(&m.class_name).map_err(|_| "invalid audio class")?;
    let normalized = super::call_target::canonical(ty);
    if !is_class(&normalized) {
        return Ok(None);
    }
    let class = owned_entry(&store.handles, locals, thread, class, true)
        .ok_or("invalid AudioTrack class reference")?;
    if class.backend != 0
        || m.backend != 0
        || m.key.is_static
        || m.key.name.as_ref() != b"<init>"
        || !reference::matches(std::str::from_utf8(&class.payload.name).unwrap_or(""), ty)
    {
        return Err("invalid AudioTrack constructor");
    }
    if normalized == PLAYER {
        if m.key.signature.as_ref() != b"()V" {
            return Ok(exception(
                locals,
                thread,
                "java/lang/UnsupportedOperationException",
                "Unsupported MediaPlayer constructor",
            ));
        }
        if store.audio_tracks.players.len() >= 32
            || store.audio_tracks.players.try_reserve(1).is_err()
        {
            return Ok(exception(
                locals,
                thread,
                "java/lang/OutOfMemoryError",
                "MediaPlayer limit",
            ));
        }
        let h = reference::local_object(store, locals, heap, thread, method, ty)
            .ok_or("MediaPlayer allocation failed")?;
        store
            .audio_tracks
            .players
            .insert(h, player::Player::default());
        return Ok(Some(h));
    }
    if normalized != AUDIO_TRACK {
        return builder::construct(
            store,
            locals,
            heap,
            thread,
            method,
            ty,
            &normalized,
            &m.key.signature,
        );
    }
    if m.key.signature.as_ref() != b"(IIIIII)V" {
        return Ok(exception(
            locals,
            thread,
            "java/lang/UnsupportedOperationException",
            "AudioTrack constructor unavailable",
        ));
    }
    let signature =
        method_signature("(IIIIII)V", false).map_err(|_| "invalid AudioTrack descriptor")?;
    let values = if a_form {
        read_jvalues(mem, args, &signature)
    } else {
        read_varargs(mem, args, &signature)
    }
    .map_err(|_| "invalid AudioTrack constructor argument frame")?;
    let v = |i: usize| values[i].bits as u32 as i32;
    let format = Format::new(v(1), v(2), v(3));
    let Some(format) = format else {
        return Ok(exception(
            locals,
            thread,
            "java/lang/IllegalArgumentException",
            "Unsupported AudioTrack PCM format",
        ));
    };
    if v(0) != 3
        || v(5) != 1
        || v(4) <= 0
        || v(4) as usize > MAX_BYTES
        || v(4) as usize % format.frame_bytes() != 0
    {
        return Ok(exception(
            locals,
            thread,
            "java/lang/IllegalArgumentException",
            "Invalid streaming AudioTrack configuration",
        ));
    }
    if store.audio_tracks.tracks.len() >= MAX_TRACKS
        || store.audio_tracks.tracks.try_reserve(1).is_err()
    {
        return Ok(exception(
            locals,
            thread,
            "java/lang/OutOfMemoryError",
            "AudioTrack resource limit",
        ));
    }
    let capacity = (v(4) as usize / format.frame_bytes()).max(format.minimum_frames());
    let handle = reference::local_object(store, locals, heap, thread, method, ty)
        .ok_or("AudioTrack object allocation failed")?;
    let track = Track::new(
        format,
        builder::Attributes::media(),
        capacity,
        store.audio_tracks.output_api(format),
    );
    store.audio_tracks.tracks.insert(handle, track);
    Ok(Some(handle))
}
pub(crate) fn minimum(rate: i32, channels: i32, encoding: i32) -> u64 {
    Format::new(rate, channels, encoding).map_or(BAD_VALUE as u32 as u64, |f| {
        (f.minimum_frames() * f.frame_bytes()) as u64
    })
}
fn bits(v: i32) -> Reply {
    Reply::Bits(v as u32 as u64)
}
const BAD_STATE: Reply = Reply::Throw(
    "java/lang/IllegalStateException",
    "AudioTrack not initialized",
);
impl<M: super::arrays::Memory> Session<'_, M> {
    pub(crate) fn audio_model(
        &mut self,
        m: &Member,
        kind: u32,
        class: &str,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<Reply, &'static str> {
        if class == PLAYER {
            return player::invoke(self, m, kind, arg);
        }
        if class == AUDIO_TRACK {
            self.audio_track(m, kind, arg)
        } else {
            builder::invoke(self, m, kind, class, arg)
        }
    }
    pub(crate) fn audio_track(
        &mut self,
        m: &Member,
        kind: u32,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<Reply, &'static str> {
        let name = std::str::from_utf8(&m.key.name).map_err(|_| "invalid AudioTrack name")?;
        let sig =
            std::str::from_utf8(&m.key.signature).map_err(|_| "invalid AudioTrack descriptor")?;
        let id = owned_entry(
            &self.store.handles,
            self.locals,
            self.thread,
            self.receiver,
            false,
        )
        .ok_or("invalid AudioTrack instance")?
        .identity;
        let Some(track) = self.store.audio_tracks.tracks.get_mut(&id) else {
            return Ok(Reply::Throw(
                "java/lang/IllegalStateException",
                "AudioTrack has no native provenance",
            ));
        };
        if kind == 0 {
            if (name, sig) == ("getAudioAttributes", "()Landroid/media/AudioAttributes;") {
                let attrs = track.attributes;
                return builder::publish_attributes(self, attrs);
            }
            if (name, sig) == ("getFormat", "()Landroid/media/AudioFormat;") {
                let format = track.format;
                return builder::publish_format(self, format);
            }
        }
        if kind == 1 {
            match (name, sig) {
                ("getState", "()I") => return Ok(bits(i32::from(track.available()))),
                ("getPlayState", "()I") => {
                    return Ok(bits(if track.available() {
                        track.state
                    } else {
                        STOPPED
                    }))
                }
                ("getAudioFormat", "()I") => return Ok(bits(track.format.encoding)),
                ("getSampleRate", "()I") => return Ok(bits(track.format.rate as i32)),
                ("getChannelCount", "()I") => return Ok(bits(track.format.channels as i32)),
                ("getBufferSizeInFrames", "()I") => return Ok(bits(track.capacity as i32)),
                ("getPlaybackHeadPosition", "()I") => {
                    return Ok(bits(track.played() as u32 as i32))
                }
                ("write", "(Ljava/nio/ByteBuffer;II)I") => {
                    let Some(source) = &track.source else {
                        return Ok(bits(INVALID_OPERATION));
                    };
                    if source.lost() {
                        return Ok(bits(DEAD_OBJECT));
                    }
                    let (h, requested, mode) = (arg(0)?, arg(1)? as i32, arg(2)? as i32);
                    if h == 0 || requested < 0 || !matches!(mode, 0 | 1) {
                        return Ok(bits(BAD_VALUE));
                    }
                    let entry =
                        owned_entry(&self.store.handles, self.locals, self.thread, h, false)
                            .ok_or("invalid AudioTrack direct buffer reference")?;
                    let Some(buffer) = self.store.direct.get_mut(&entry.identity) else {
                        return Ok(bits(BAD_VALUE));
                    };
                    if requested as u64 > buffer.audio_remaining() {
                        return Ok(bits(BAD_VALUE));
                    }
                    let frame = track.format.frame_bytes();
                    let take = (requested as usize)
                        .min(MAX_WRITE_BYTES)
                        .min(track.capacity * frame)
                        / frame
                        * frame;
                    let bytes = match buffer.audio_copy(self.heap, take) {
                        Ok(bytes) => bytes,
                        Err(super::direct::AudioReadError::Stale) => return Ok(bits(BAD_VALUE)),
                        Err(super::direct::AudioReadError::Allocation) => return Ok(bits(-1)),
                    };
                    if take == 0 {
                        return Ok(bits(0));
                    }
                    let status = source.write(
                        &bytes,
                        if mode == 0 && track.state == PLAYING {
                            50
                        } else {
                            0
                        },
                    );
                    return Ok(bits(match status {
                        1 => {
                            buffer.audio_advance(take);
                            track.submitted = track.submitted.saturating_add((take / frame) as u64);
                            take as i32
                        }
                        0 => 0,
                        -2 => DEAD_OBJECT,
                        _ => BAD_VALUE,
                    }));
                }
                ("write", "([SII)I" | "([BII)I" | "([SIII)I" | "([BIII)I" | "([FIII)I") => {
                    let Some(source) = &track.source else {
                        return Ok(bits(INVALID_OPERATION));
                    };
                    if source.lost() {
                        return Ok(bits(DEAD_OBJECT));
                    }
                    let floats = sig.starts_with("([F");
                    if floats != (track.format.encoding == 4) {
                        return Ok(bits(INVALID_OPERATION));
                    }
                    let mode = if sig.ends_with("III)I") {
                        arg(3)? as i32
                    } else {
                        0
                    };
                    if !matches!(mode, 0 | 1) {
                        return Ok(bits(BAD_VALUE));
                    }
                    let data = arg(0)?;
                    let start = arg(1)? as i32;
                    let count = arg(2)? as i32;
                    if data == 0 || start < 0 || count < 0 {
                        return Ok(bits(BAD_VALUE));
                    }
                    let short = sig.starts_with("([S");
                    let (tag, width) = if floats {
                        (b'F' as usize, 4)
                    } else if short {
                        (b'S' as usize, 2)
                    } else {
                        (1, 1)
                    };
                    let array =
                        owned_entry(&self.store.handles, self.locals, self.thread, data, false)
                            .ok_or("invalid AudioTrack array handle")?;
                    let Some(bytes) = self.arrays.bytes(array.identity, tag) else {
                        return Ok(bits(BAD_VALUE));
                    };
                    let Some(slice) = bytes.get(
                        start as usize * width
                            ..(start as usize)
                                .checked_add(count as usize)
                                .and_then(|v| v.checked_mul(width))
                                .ok_or("AudioTrack array overflow")?,
                    ) else {
                        return Ok(bits(BAD_VALUE));
                    };
                    let frame = track.format.frame_bytes();
                    let take = slice.len().min(MAX_WRITE_BYTES).min(track.capacity * frame) / frame
                        * frame;
                    if take == 0 {
                        return Ok(bits(0));
                    }
                    let accepted = source.write(
                        &slice[..take],
                        if mode == 0 && track.state == PLAYING {
                            50
                        } else {
                            0
                        },
                    );
                    return Ok(bits(match accepted {
                        1 => {
                            track.submitted = track.submitted.saturating_add((take / frame) as u64);
                            (take / width) as i32
                        }
                        0 => 0,
                        -2 => DEAD_OBJECT,
                        _ => BAD_VALUE,
                    }));
                }
                ("setVolume", "(F)I") | ("setStereoVolume", "(FF)I") => {
                    let Some(source) = &track.source else {
                        return Ok(bits(INVALID_OPERATION));
                    };
                    if source.lost() {
                        return Ok(bits(DEAD_OBJECT));
                    }
                    let left = f32::from_bits(arg(0)? as u32);
                    let right = if name == "setVolume" {
                        left
                    } else {
                        f32::from_bits(arg(1)? as u32)
                    };
                    if left.is_nan() || right.is_nan() {
                        return Ok(Reply::Throw(
                            "java/lang/IllegalArgumentException",
                            "NaN AudioTrack gain",
                        ));
                    }
                    let (left, right) = (left.clamp(0.0, 1.0), right.clamp(0.0, 1.0));
                    if let Some(set) = self.store.audio_tracks.channel_gains {
                        // Source owns the handle and keeps it live while invoking the sink.
                        match unsafe { set(source.handle, left, right) } {
                            1 => return Ok(bits(0)),
                            -1 => (), // optional extension absent from this older helper
                            _ => return Ok(bits(INVALID_OPERATION)),
                        }
                    }
                    if left != right {
                        return Ok(bits(INVALID_OPERATION));
                    }
                    let gain = left;
                    let mb = if gain == 0.0 {
                        -9600
                    } else {
                        (2000.0 * gain.log10()).round().clamp(-9600.0, 0.0) as i32
                    };
                    return Ok(bits(if source.volume(mb, gain == 0.0) {
                        0
                    } else {
                        INVALID_OPERATION
                    }));
                }
                _ => {}
            }
        }
        if kind == 6 && sig == "()V" {
            if name == "release" {
                track.source = None;
                track.state = STOPPED;
                track.submitted = 0;
                track.base = 0;
                return Ok(bits(0));
            }
            if !track.available() {
                return Ok(BAD_STATE);
            }
            let source = track.source.as_ref().unwrap();
            match name {
                "play" => {
                    source.playing(true);
                    track.state = PLAYING;
                    return Ok(bits(0));
                }
                "pause" => {
                    source.playing(false);
                    track.state = PAUSED;
                    return Ok(bits(0));
                }
                "flush" => {
                    // Android streaming flush has no effect while playing.
                    if track.state != PLAYING {
                        track.reset();
                    }
                    return Ok(bits(0));
                }
                "stop" => {
                    // Preserve the real drain on an active stream. A
                    // blocked/lost device must not silently report a drain.
                    if track.state == PLAYING {
                        let end = Instant::now() + Duration::from_millis(250);
                        while track.played() < track.submitted
                            && !source.lost()
                            && Instant::now() < end
                        {
                            std::thread::sleep(Duration::from_millis(2));
                        }
                        if track.played() < track.submitted || source.lost() {
                            return Ok(Reply::Throw(
                                "java/lang/IllegalStateException",
                                "AudioTrack drain did not complete",
                            ));
                        }
                    }
                    source.playing(false);
                    track.state = STOPPED;
                    track.reset();
                    return Ok(bits(0));
                }
                _ => {}
            }
        }
        Ok(Reply::Throw(
            "java/lang/UnsupportedOperationException",
            "Unsupported native AudioTrack method",
        ))
    }
}
