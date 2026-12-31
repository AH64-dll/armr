//! Audio-only MediaPlayer for a mounted guest file. The Java object owns
//! its retained file and its feeder. There is no timer-driven pretend sound.
use super::{bits, AudioApi};
use crate::{
    files::audio_wave::{transport::Playback, Wave},
    jni::{
        arrays::Memory,
        call_target::owned_entry,
        dispatch::{Call, Reply},
        members::Member,
        stateful::Session,
    },
    opensl_queue::Sink,
};
use std::ffi::c_void;
#[derive(Default, Eq, PartialEq, Clone, Copy)]
enum Phase {
    #[default]
    Idle,
    Initialized,
    Prepared,
    Started,
    Paused,
    Stopped,
    Completed,
    Error,
    Released,
}
#[derive(Default)]
pub(super) struct Player {
    phase: Phase,
    wave: Option<Wave>,
    run: Option<Run>,
    looping: bool,
}
struct Endpoint {
    api: AudioApi,
    handle: u64,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        unsafe { (self.api.close)(self.handle) }
    }
}
// Fields drop in declaration order. The transport joins its feeder before
// its boxed endpoint is destroyed. The callbacks access no guest memory.
struct Run {
    play: std::sync::Mutex<Playback>,
    _sink: Box<Endpoint>,
}
impl Run {
    fn open(w: &Wave, api: AudioApi) -> Option<Self> {
        let fmt = w.info();
        let raw = unsafe { (api.open)(fmt.sample_rate, fmt.channels, 8192) };
        if raw == 0 {
            return None;
        }
        let mut ep = Box::new(Endpoint { api, handle: raw });
        unsafe extern "C" fn write(c: *mut c_void, p: *const u8, n: usize) -> i32 {
            let e = unsafe { &*c.cast::<Endpoint>() };
            unsafe { (e.api.write)(e.handle, p, n, 0) }
        }
        unsafe extern "C" fn playing(c: *mut c_void, v: i32) {
            let e = unsafe { &*c.cast::<Endpoint>() };
            unsafe { (e.api.playing)(e.handle, v) }
        }
        unsafe extern "C" fn clear(c: *mut c_void) {
            let e = unsafe { &*c.cast::<Endpoint>() };
            unsafe { (e.api.clear)(e.handle) }
        }
        unsafe extern "C" fn frames(c: *mut c_void) -> u64 {
            let e = unsafe { &*c.cast::<Endpoint>() };
            unsafe { (e.api.position)(e.handle) }
        }
        unsafe extern "C" fn lost(c: *mut c_void) -> i32 {
            let e = unsafe { &*c.cast::<Endpoint>() };
            unsafe { (e.api.lost)(e.handle) }
        }
        let sink = Sink {
            ctx: (&mut *ep as *mut Endpoint).cast(),
            write,
            play: playing,
            clear,
            frames,
            lost,
        };
        Some(Self {
            play: std::sync::Mutex::new(Playback::new(w.clone(), sink)?),
            _sink: ep,
        })
    }
}
const STATE: Reply = Reply::Throw(
    "java/lang/IllegalStateException",
    "MediaPlayer not in a valid playback state",
);
const IO: Reply = Reply::Throw(
    "java/io/IOException",
    "Cannot open or prepare the mounted audio source",
);
impl Player {
    fn control(&self, op: u32, value: u32) -> Option<u32> {
        self.run.as_ref()?.play.lock().ok()?.control(op, value)
    }
    fn sync(&mut self) {
        if let Some(run) = &self.run {
            if run.play.lock().map_or(true, |p| p.failed()) {
                self.phase = Phase::Error
            } else if self.phase == Phase::Started && self.control(0, 0) == Some(2) {
                self.phase = Phase::Completed
            }
        }
    }
    fn playable(&self) -> bool {
        matches!(
            self.phase,
            Phase::Prepared | Phase::Started | Phase::Paused | Phase::Completed
        )
    }
}
pub(super) fn invoke<M: Memory>(
    s: &mut Session<'_, M>,
    m: &Member,
    kind: u32,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Result<Reply, &'static str> {
    let id = owned_entry(&s.store.handles, s.locals, s.thread, s.receiver, false)
        .ok_or("invalid MediaPlayer")?
        .identity;
    let name = m.key.name.as_ref();
    let sig = m.key.signature.as_ref();
    let state = s.store.audio_tracks.players.get(&id).map(|p| p.phase);
    let Some(state) = state else { return Ok(STATE) };
    if (kind, name, sig) == (6, b"setDataSource", b"(Ljava/lang/String;)V") {
        if state != Phase::Idle {
            return Ok(STATE);
        }
        let h = arg(0)?;
        if h == 0 {
            return Ok(Reply::Throw(
                "java/lang/IllegalArgumentException",
                "Missing audio path",
            ));
        }
        let call = Call {
            store: s.store,
            locals: s.locals,
            thread: s.thread,
            files: s.files,
            receiver: s.receiver,
            args: s.args,
        };
        let path = armr_jni::text::JavaString::from_storage(call.string(h)?)
            .ok()
            .and_then(|v| String::from_utf16(v.units()).ok());
        let w = path
            .as_deref()
            .and_then(|p| Wave::open_java(s.files?, p, s.store.audio_tracks.vorbis));
        let Some(w) = w else { return Ok(IO) };
        let p = s.store.audio_tracks.players.get_mut(&id).unwrap();
        p.wave = Some(w);
        p.phase = Phase::Initialized;
        return Ok(bits(0));
    }
    if kind == 6
        && name == b"setDataSource"
        && matches!(
            sig,
            b"(Landroid/content/res/AssetFileDescriptor;)V"
                | b"(Ljava/io/FileDescriptor;)V"
                | b"(Ljava/io/FileDescriptor;JJ)V"
        )
    {
        if state != Phase::Idle {
            return Ok(STATE);
        }
        let invalid = Reply::Throw(
            "java/lang/IllegalArgumentException",
            "Invalid file descriptor or extent",
        );
        let h = arg(0)?;
        if h == 0 {
            return Ok(invalid);
        }
        let is_file = sig.starts_with(b"(Ljava/io/FileDescriptor;");
        let descriptor = owned_entry(&s.store.handles, s.locals, s.thread, h, false)
            .and_then(|e| s.store.assets.player_descriptor(e.identity, is_file));
        let Some(d) = descriptor else {
            return Ok(if is_file { invalid } else { IO });
        };
        let (offset, length) = if sig == b"(Ljava/io/FileDescriptor;JJ)V" {
            let (a, b) = (arg(1)? as i64, arg(2)? as i64);
            if a < 0 || b < 0 {
                return Ok(invalid);
            }
            (a as u64, b as u64)
        } else {
            (0, d.length)
        };
        let Some(w) = s.files.and_then(|fs| {
            Wave::open_java_descriptor(fs, &d, offset, length, s.store.audio_tracks.vorbis)
        }) else {
            return Ok(IO);
        };
        let p = s.store.audio_tracks.players.get_mut(&id).unwrap();
        p.wave = Some(w);
        p.phase = Phase::Initialized;
        return Ok(bits(0));
    }
    let api = s.store.audio_tracks.api;
    let p = s.store.audio_tracks.players.get_mut(&id).unwrap();
    p.sync();
    let out = match (kind, name, sig) {
        (6, b"release", b"()V") => {
            *p = Player {
                phase: Phase::Released,
                ..Default::default()
            };
            bits(0)
        }
        _ if p.phase == Phase::Released => STATE,
        (6, b"reset", b"()V") => {
            *p = Player::default();
            bits(0)
        }
        (6, b"prepare", b"()V") => {
            if !matches!(p.phase, Phase::Initialized | Phase::Stopped) {
                return Ok(STATE);
            }
            p.run = None;
            let Some(run) = p.wave.as_ref().and_then(|w| Run::open(w, api?)) else {
                p.phase = Phase::Error;
                return Ok(IO);
            };
            p.run = Some(run);
            if p.control(5, u32::from(p.looping)).is_none() {
                p.phase = Phase::Error;
                return Ok(IO);
            }
            p.phase = Phase::Prepared;
            bits(0)
        }
        (6, b"start", b"()V") if p.playable() => {
            if (p.phase == Phase::Completed && p.control(4, 0).is_none())
                || p.control(1, 3).is_none()
            {
                p.phase = Phase::Error;
                return Ok(STATE);
            }
            p.phase = Phase::Started;
            bits(0)
        }
        (6, b"pause", b"()V")
            if matches!(p.phase, Phase::Started | Phase::Paused | Phase::Completed) =>
        {
            if p.control(1, 2).is_none() {
                return Ok(STATE);
            }
            p.phase = Phase::Paused;
            bits(0)
        }
        (6, b"stop", b"()V") if p.playable() || p.phase == Phase::Stopped => {
            if p.control(1, 1).is_none() {
                return Ok(STATE);
            }
            p.phase = Phase::Stopped;
            bits(0)
        }
        (6, b"seekTo", b"(I)V") if p.playable() => {
            let ms = (arg(0)? as i32).max(0) as u32;
            if p.control(4, ms).is_none() {
                return Ok(STATE);
            }
            if p.phase == Phase::Completed {
                p.phase = Phase::Paused
            }
            bits(0)
        }
        (6, b"setLooping", b"(Z)V") if p.phase != Phase::Error => {
            let v = arg(0)? != 0;
            if p.run.is_some() && p.control(5, u32::from(v)).is_none() {
                return Ok(STATE);
            }
            p.looping = v;
            bits(0)
        }
        (3, b"isLooping", b"()Z") if p.phase != Phase::Error => bits(i32::from(p.looping)),
        (3, b"isPlaying", b"()Z") if p.playable() || p.phase == Phase::Stopped => {
            bits(i32::from(p.phase == Phase::Started))
        }
        (1, b"getDuration", b"()I") if p.playable() || p.phase == Phase::Stopped => p
            .control(3, 0)
            .map_or(STATE, |v| bits(v.min(i32::MAX as u32) as i32)),
        (1, b"getCurrentPosition", b"()I") if p.playable() || p.phase == Phase::Stopped => p
            .control(2, 0)
            .map_or(STATE, |v| bits(v.min(i32::MAX as u32) as i32)),
        (6, b"start" | b"pause" | b"stop", b"()V")
        | (6, b"seekTo", b"(I)V")
        | (1, b"getDuration" | b"getCurrentPosition", b"()I")
        | (3, b"isPlaying" | b"isLooping", b"()Z")
        | (6, b"setLooping", b"(Z)V") => STATE,
        _ => Reply::Throw(
            "java/lang/UnsupportedOperationException",
            "Unsupported native audio-only MediaPlayer method",
        ),
    };
    Ok(out)
}
