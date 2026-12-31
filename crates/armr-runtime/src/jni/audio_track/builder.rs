//! Narrow modern AudioAttributes/AudioFormat/AudioTrack builders. Values
//! are identity-backed snapshots; real source creation uses the same
//! PCM16 stream contract as the historical constructor.
use super::{bits, exception, Format, Track, AUDIO_TRACK, MAX_BYTES, MAX_TRACKS};
use crate::{
    heap::Heap,
    jni::{
        arrays::Memory, call_target::owned_entry, dispatch::Reply, locals::Locals, members::Member,
        payload::Store, reference, stateful::Session,
    },
};
use std::collections::HashMap;
const ATTR: &str = "android/media/AudioAttributes";
const ATTR_BUILDER: &str = "android/media/AudioAttributes$Builder";
const FMT: &str = "android/media/AudioFormat";
const FMT_BUILDER: &str = "android/media/AudioFormat$Builder";
const TRACK_BUILDER: &str = "android/media/AudioTrack$Builder";
const MAX_MODELS: usize = 256;
#[derive(Clone, Copy, Default)]
pub(super) struct Attributes {
    usage: i32,
    content: i32,
}
impl Attributes {
    pub(super) fn media() -> Self {
        Self {
            usage: 1,
            content: 0,
        }
    }
}
#[derive(Clone, Copy, Default)]
struct FormatSpec {
    rate: i32,
    mask: i32,
    encoding: i32,
}
#[derive(Clone, Copy, Default)]
struct StreamSpec {
    attrs: Option<Attributes>,
    format: Option<FormatSpec>,
    bytes: Option<i32>,
}
#[derive(Clone, Copy)]
enum Model {
    AttrBuilder(Attributes),
    Attrs(Attributes),
    FmtBuilder(FormatSpec),
    Fmt(FormatSpec),
    TrackBuilder(StreamSpec),
}
#[derive(Default)]
pub(super) struct Models(HashMap<u64, Model>);
impl Models {
    pub(super) fn discard(&mut self, id: u64) {
        self.0.remove(&id);
    }
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
    fn reserve(&mut self) -> bool {
        self.0.len() < MAX_MODELS && self.0.try_reserve(1).is_ok()
    }
}
pub(crate) fn is_class(class: &str) -> bool {
    matches!(
        class,
        AUDIO_TRACK | super::PLAYER | ATTR | ATTR_BUILDER | FMT | FMT_BUILDER | TRACK_BUILDER
    )
}
#[allow(clippy::too_many_arguments)]
pub(super) fn construct(
    store: &mut Store,
    locals: &mut Locals,
    heap: &Heap,
    thread: u64,
    method: u64,
    ty: &str,
    class: &str,
    sig: &[u8],
) -> Result<Option<u64>, &'static str> {
    let model = match (class, sig) {
        (ATTR_BUILDER, b"()V") => Model::AttrBuilder(Attributes::default()),
        (FMT_BUILDER, b"()V") => Model::FmtBuilder(FormatSpec::default()),
        (TRACK_BUILDER, b"()V") => Model::TrackBuilder(StreamSpec::default()),
        _ => {
            return Ok(exception(
                locals,
                thread,
                "java/lang/UnsupportedOperationException",
                "Unsupported audio builder constructor",
            ))
        }
    };
    if !store.audio_tracks.models.reserve() {
        return Ok(exception(
            locals,
            thread,
            "java/lang/OutOfMemoryError",
            "Audio model resource limit",
        ));
    }
    let id = reference::local_object(store, locals, heap, thread, method, ty)
        .ok_or("audio builder allocation failed")?;
    store.audio_tracks.models.0.insert(id, model);
    Ok(Some(id))
}
const INVALID: Reply = Reply::Throw(
    "java/lang/IllegalArgumentException",
    "Unsupported audio stream configuration",
);
const UNSUPPORTED: Reply = Reply::Throw(
    "java/lang/UnsupportedOperationException",
    "Unsupported native audio model method",
);
const STATE: Reply = Reply::Throw(
    "java/lang/IllegalStateException",
    "Audio model has no native provenance",
);
const NULL: Reply = Reply::Throw("java/lang/NullPointerException", "Null audio configuration");
const OOM: Reply = Reply::Throw("java/lang/OutOfMemoryError", "Audio model resource limit");
fn publish<M: Memory>(
    session: &mut Session<'_, M>,
    ty: &str,
    model: Model,
) -> Result<Reply, &'static str> {
    if !session.store.audio_tracks.models.reserve() {
        return Ok(OOM);
    }
    let h = reference::local_object(
        session.store,
        session.locals,
        session.heap,
        session.thread,
        0,
        ty,
    )
    .ok_or("audio model object allocation failed")?;
    session.store.audio_tracks.models.0.insert(h, model);
    Ok(Reply::Bits(h))
}
pub(super) fn publish_attributes<M: Memory>(
    session: &mut Session<'_, M>,
    attrs: Attributes,
) -> Result<Reply, &'static str> {
    publish(
        session,
        "Landroid/media/AudioAttributes;",
        Model::Attrs(attrs),
    )
}
pub(super) fn publish_format<M: Memory>(
    session: &mut Session<'_, M>,
    format: Format,
) -> Result<Reply, &'static str> {
    publish(
        session,
        "Landroid/media/AudioFormat;",
        Model::Fmt(FormatSpec {
            rate: format.rate as i32,
            mask: if format.channels == 1 { 4 } else { 12 },
            encoding: format.encoding,
        }),
    )
}
fn value_arg<M: Memory>(s: &Session<'_, M>, h: u64) -> Option<Model> {
    let e = owned_entry(&s.store.handles, s.locals, s.thread, h, false)?;
    s.store.audio_tracks.models.0.get(&e.identity).copied()
}
pub(super) fn invoke<M: Memory>(
    s: &mut Session<'_, M>,
    m: &Member,
    kind: u32,
    class: &str,
    arg: impl Fn(usize) -> Result<u64, &'static str>,
) -> Result<Reply, &'static str> {
    let name = std::str::from_utf8(&m.key.name).map_err(|_| "invalid audio method")?;
    let sig = std::str::from_utf8(&m.key.signature).map_err(|_| "invalid audio signature")?;
    let entry = owned_entry(&s.store.handles, s.locals, s.thread, s.receiver, false)
        .ok_or("invalid audio object")?;
    let id = entry.identity;
    let Some(model) = s.store.audio_tracks.models.0.get(&id).copied() else {
        return Ok(STATE);
    };
    let updated = match (model, class, kind, name, sig) {
        (
            Model::AttrBuilder(mut v),
            ATTR_BUILDER,
            0,
            "setUsage",
            "(I)Landroid/media/AudioAttributes$Builder;",
        ) => {
            let usage = arg(0)? as i32;
            if !matches!(usage, 0 | 1 | 14) {
                return Ok(INVALID);
            }
            v.usage = usage;
            Model::AttrBuilder(v)
        }
        (
            Model::AttrBuilder(mut v),
            ATTR_BUILDER,
            0,
            "setContentType",
            "(I)Landroid/media/AudioAttributes$Builder;",
        ) => {
            let content = arg(0)? as i32;
            if !(0..=4).contains(&content) {
                return Ok(INVALID);
            }
            v.content = content;
            Model::AttrBuilder(v)
        }
        (Model::AttrBuilder(v), ATTR_BUILDER, 0, "build", "()Landroid/media/AudioAttributes;") => {
            return publish(s, "Landroid/media/AudioAttributes;", Model::Attrs(v))
        }
        (Model::Attrs(v), ATTR, 1, "getUsage", "()I") => return Ok(bits(v.usage)),
        (Model::Attrs(v), ATTR, 1, "getContentType", "()I") => return Ok(bits(v.content)),
        (
            Model::FmtBuilder(mut v),
            FMT_BUILDER,
            0,
            "setSampleRate",
            "(I)Landroid/media/AudioFormat$Builder;",
        ) => {
            let rate = arg(0)? as i32;
            if !(8000..=192000).contains(&rate) {
                return Ok(INVALID);
            }
            v.rate = rate;
            Model::FmtBuilder(v)
        }
        (
            Model::FmtBuilder(mut v),
            FMT_BUILDER,
            0,
            "setEncoding",
            "(I)Landroid/media/AudioFormat$Builder;",
        ) => {
            let encoding = arg(0)? as i32;
            if !matches!(encoding, 2 | 4) {
                return Ok(INVALID);
            }
            v.encoding = encoding;
            Model::FmtBuilder(v)
        }
        (
            Model::FmtBuilder(mut v),
            FMT_BUILDER,
            0,
            "setChannelMask",
            "(I)Landroid/media/AudioFormat$Builder;",
        ) => {
            let mask = arg(0)? as i32;
            if !matches!(mask, 4 | 12) {
                return Ok(INVALID);
            }
            v.mask = mask;
            Model::FmtBuilder(v)
        }
        (Model::FmtBuilder(v), FMT_BUILDER, 0, "build", "()Landroid/media/AudioFormat;") => {
            if Format::new(v.rate, v.mask, v.encoding).is_none() {
                return Ok(INVALID);
            }
            return publish(s, "Landroid/media/AudioFormat;", Model::Fmt(v));
        }
        (Model::Fmt(v), FMT, 1, "getSampleRate", "()I") => return Ok(bits(v.rate)),
        (Model::Fmt(v), FMT, 1, "getEncoding", "()I") => return Ok(bits(v.encoding)),
        (Model::Fmt(v), FMT, 1, "getChannelMask", "()I") => return Ok(bits(v.mask)),
        (Model::Fmt(v), FMT, 1, "getChannelCount", "()I") => {
            return Ok(bits(if v.mask == 4 { 1 } else { 2 }))
        }
        (
            Model::TrackBuilder(mut v),
            TRACK_BUILDER,
            0,
            "setAudioAttributes",
            "(Landroid/media/AudioAttributes;)Landroid/media/AudioTrack$Builder;",
        ) => {
            let h = arg(0)?;
            if h == 0 {
                return Ok(NULL);
            }
            let Some(Model::Attrs(a)) = value_arg(s, h) else {
                return Ok(STATE);
            };
            v.attrs = Some(a);
            Model::TrackBuilder(v)
        }
        (
            Model::TrackBuilder(mut v),
            TRACK_BUILDER,
            0,
            "setAudioFormat",
            "(Landroid/media/AudioFormat;)Landroid/media/AudioTrack$Builder;",
        ) => {
            let h = arg(0)?;
            if h == 0 {
                return Ok(NULL);
            }
            let Some(Model::Fmt(f)) = value_arg(s, h) else {
                return Ok(STATE);
            };
            v.format = Some(f);
            Model::TrackBuilder(v)
        }
        (
            Model::TrackBuilder(mut v),
            TRACK_BUILDER,
            0,
            "setBufferSizeInBytes",
            "(I)Landroid/media/AudioTrack$Builder;",
        ) => {
            let bytes = arg(0)? as i32;
            if bytes <= 0 || bytes as usize > MAX_BYTES {
                return Ok(INVALID);
            }
            v.bytes = Some(bytes);
            Model::TrackBuilder(v)
        }
        (
            Model::TrackBuilder(v),
            TRACK_BUILDER,
            0,
            "setTransferMode",
            "(I)Landroid/media/AudioTrack$Builder;",
        ) => {
            if arg(0)? as i32 != 1 {
                return Ok(INVALID);
            }
            Model::TrackBuilder(v)
        }
        (Model::TrackBuilder(v), TRACK_BUILDER, 0, "build", "()Landroid/media/AudioTrack;") => {
            let Some(spec) = v.format else {
                return Ok(INVALID);
            };
            let Some(format) = Format::new(spec.rate, spec.mask, spec.encoding) else {
                return Ok(INVALID);
            };
            let bytes = v
                .bytes
                .map_or(format.minimum_frames() * format.frame_bytes(), |n| {
                    n as usize
                });
            if bytes % format.frame_bytes() != 0 {
                return Ok(INVALID);
            }
            if s.store.audio_tracks.tracks.len() >= MAX_TRACKS
                || s.store.audio_tracks.tracks.try_reserve(1).is_err()
            {
                return Ok(OOM);
            }
            let capacity = (bytes / format.frame_bytes()).max(format.minimum_frames());
            let track = Track::new(
                format,
                v.attrs.unwrap_or_else(Attributes::media),
                capacity,
                s.store.audio_tracks.output_api(format),
            );
            if !track.available() {
                return Ok(Reply::Throw(
                    "java/lang/UnsupportedOperationException",
                    "AudioTrack output device unavailable",
                ));
            }
            let h = reference::local_object(
                s.store,
                s.locals,
                s.heap,
                s.thread,
                0,
                "Landroid/media/AudioTrack;",
            )
            .ok_or("AudioTrack builder allocation failed")?;
            s.store.audio_tracks.tracks.insert(h, track);
            return Ok(Reply::Bits(h));
        }
        _ => return Ok(UNSUPPORTED),
    };
    s.store.audio_tracks.models.0.insert(id, updated);
    Ok(Reply::LocalAlias(s.receiver))
}
