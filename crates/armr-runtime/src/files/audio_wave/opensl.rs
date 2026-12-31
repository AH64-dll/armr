//! Rust owns OpenSL file-source negotiation. A declaration may narrow the
//! byte-detected format but can never turn the wrong bytes into a decoder.
use super::{DecoderApi, Files, Info, Wave};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub(super) const WAV: u8 = 1;
pub(super) const OGG: u8 = 2;
pub(super) const MP3: u8 = 4;
pub(super) const ALL: u8 = WAV | OGG | MP3;

fn formats(container: u32, mime: Option<&[u8]>) -> u8 {
    let c = match container {
        1 => ALL,
        9 => MP3,
        15 => WAV,
        29 => OGG,
        _ => 0,
    };
    let Some(m) = mime else { return c };
    // MIME type and subtype are ASCII case-insensitive. Parameters are
    // currently unsupported, not silently discarded (e.g. a different codec).
    let any = |names: &[&[u8]]| names.iter().any(|n| m.eq_ignore_ascii_case(n));
    c & if any(&[
        b"audio/wav",
        b"audio/wave",
        b"audio/x-wav",
        b"audio/vnd.wave",
    ]) {
        WAV
    } else if any(&[b"audio/ogg", b"application/ogg", b"audio/vorbis"]) {
        OGG
    } else if any(&[b"audio/mpeg", b"audio/mp3", b"audio/x-mp3"]) {
        MP3
    } else {
        0
    }
}

#[repr(C)]
pub struct Source {
    container: u32,
    fd: i32,
    offset: i64,
    length: i64,
    uri: *const u8,
    uri_size: usize,
    mime: *const u8,
    mime_size: usize,
}

/// # Safety
/// The host supplies a live file table, valid read-only descriptor, optional
/// bounded slices/vtable, and a writable info slot. All fd numbers are guest
/// capabilities; URI paths can only resolve on already authorized mounts.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_open_source_v1(
    fs: *const Files,
    source: *const Source,
    vorbis: *const DecoderApi,
    info: *mut Info,
) -> *mut Wave {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let out = unsafe { info.as_mut() }?;
        *out = Info::default();
        let fs = unsafe { fs.as_ref() }?;
        let src = unsafe { source.as_ref() }?;
        let mime = if src.mime.is_null() {
            if src.mime_size != 0 {
                return None;
            }
            None
        } else {
            if src.mime_size > 1024 {
                return None;
            }
            Some(unsafe { std::slice::from_raw_parts(src.mime, src.mime_size) })
        };
        let allowed = formats(src.container, mime);
        if allowed == 0 {
            return None;
        }
        let (record, base, length) = if src.uri.is_null() {
            if src.fd < 0 || src.uri_size != 0 || src.length < -1 {
                return None;
            }
            (
                fs.record(src.fd).ok()?,
                u64::try_from(src.offset).ok()?,
                src.length,
            )
        } else {
            if src.fd != -1
                || src.offset != 0
                || src.length != -1
                || !(1..=16_384).contains(&src.uri_size)
            {
                return None;
            }
            let bytes = unsafe { std::slice::from_raw_parts(src.uri, src.uri_size) };
            (Wave::uri_record(fs, bytes)?, 0, -1)
        };
        let w = Wave::detected_record(
            fs,
            record,
            base,
            length,
            unsafe { vorbis.as_ref() }.copied(),
            allowed,
        )?;
        *out = w.info;
        Some(Box::into_raw(Box::new(w)))
    }));
    result.ok().flatten().unwrap_or(std::ptr::null_mut())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn container_and_exact_case_insensitive_media_type_must_agree() {
        assert_eq!(formats(1, None), ALL);
        assert_eq!(formats(1, Some(b"AuDiO/X-WaV")), WAV);
        assert_eq!(formats(29, Some(b"Application/OGG")), OGG);
        assert_eq!(formats(9, Some(b"Audio/MpEg")), MP3);
        assert_eq!(formats(29, Some(b"audio/wav")), 0);
        assert_eq!(formats(1, Some(b"audio/ogg;codecs=opus")), 0);
        assert_eq!(formats(1, Some(b"")), 0);
        assert_eq!(formats(666, None), 0);
        assert_eq!(formats(1, Some(b"audio/wav\0junk")), 0);
    }
}
