//! A bounded view of an already-open guest regular file. The descriptor table
//! is consulted once: closing/reusing the guest fd cannot retarget playback.
//! File URIs must resolve through an explicit guest mount. No ambient host
//! path, network URI or guest-memory pointer is accepted. Compressed media
//! uses the host's built-in Vorbis decoder or the bounded Rust MP3 decoder.
mod mp3;
mod opensl;
pub(crate) mod transport;
pub(crate) use vorbis::DecoderApi;
mod vorbis;

use super::{lock, Files, Open, OpenOptions, Record, Source};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

const MAX_CHUNKS: usize = 1024;
const MAX_READ_BYTES: usize = 64 * 1024;
#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct Info {
    pub sample_rate: u32,
    pub channels: u32,
    pub bits: u32,
    pub is_float: u32,
    pub frames: u64,
}
#[derive(Clone)]
enum Decoder {
    Vorbis(Arc<Mutex<vorbis::Decoder>>),
    Mp3(Arc<mp3::Decoded>),
}
#[derive(Clone)]
pub struct Wave {
    record: Record,
    data: u64,
    info: Info,
    decoder: Option<Decoder>,
}
fn u16le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}
fn u32le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
// Called under the corresponding descriptor's lock. On every platform
// duplicate guest fds and the playback view observe the same protected Open.
fn read_at(mut file: &File, at: u64, buf: &mut [u8]) -> Option<()> {
    let before = file.stream_position().ok()?;
    let result = file
        .seek(SeekFrom::Start(at))
        .and_then(|_| file.read_exact(buf));
    let restored = file.seek(SeekFrom::Start(before));
    result.and(restored).ok()?;
    Some(())
}
fn parse(file: &File, base: u64, limit: u64) -> Option<(Info, u64)> {
    let mut header = [0u8; 12];
    if limit < 12 {
        return None;
    }
    read_at(file, base, &mut header)?;
    if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
        return None;
    }
    let end = 8 + u64::from(u32le(&header[4..]));
    if !(12..=limit).contains(&end) {
        return None;
    }
    let mut pos = 12;
    let mut fmt = None;
    let mut data = None;
    for _ in 0..MAX_CHUNKS {
        if pos == end {
            break;
        }
        if end - pos < 8 {
            return None;
        }
        let mut h = [0; 8];
        read_at(file, base.checked_add(pos)?, &mut h)?;
        let n = u64::from(u32le(&h[4..]));
        pos += 8;
        let next = pos.checked_add(n + (n & 1))?;
        if next > end {
            return None;
        }
        if &h[..4] == b"fmt " {
            if fmt.is_some() || n < 16 {
                return None;
            }
            let mut f = [0; 16];
            read_at(file, base.checked_add(pos)?, &mut f)?;
            let kind = u16le(&f);
            let ch = u32::from(u16le(&f[2..]));
            let rate = u32le(&f[4..]);
            let bits = u32::from(u16le(&f[14..]));
            if !(1..=2).contains(&ch)
                || !(8000..=192000).contains(&rate)
                || !matches!((kind, bits), (1, 8 | 16 | 24 | 32) | (3, 32))
            {
                return None;
            }
            let bpf = ch * (bits / 8);
            if u32::from(u16le(&f[12..])) != bpf || u32le(&f[8..]) != rate * bpf {
                return None;
            }
            fmt = Some(Info {
                sample_rate: rate,
                channels: ch,
                bits,
                is_float: u32::from(kind == 3),
                frames: 0,
            });
        } else if &h[..4] == b"data" {
            if data.is_some() {
                return None;
            }
            data = Some((base.checked_add(pos)?, n));
        }
        pos = next;
    }
    if pos != end {
        return None;
    }
    let (at, n) = data?;
    let mut fmt = fmt?;
    let bpf = u64::from(fmt.channels * fmt.bits / 8);
    if n == 0 || n % bpf != 0 {
        return None;
    }
    fmt.frames = n / bpf;
    Some((fmt, at))
}
// Admit only absolute host-free file URLs. Decode each escaped byte
// exactly once before consulting the same VFS that authorizes guest fds.
// Refuse encoded separators, traversal, authority, query and fragment syntax;
// a percent escape cannot select an alternate mount or native host path.
fn file_uri_path(uri: &[u8], max: usize) -> Option<String> {
    let raw = uri.strip_prefix(b"file://")?;
    if raw.first() != Some(&b'/')
        || raw.starts_with(b"//")
        || raw.ends_with(b"/")
        || raw.len() > max.saturating_mul(3)
    {
        return None;
    }
    let mut path = Vec::with_capacity(raw.len().min(max));
    let mut i = 0;
    while i < raw.len() {
        let mut byte = raw[i];
        i += 1;
        if byte == b'%' {
            let hi = char::from(*raw.get(i)?).to_digit(16)? as u8;
            let lo = char::from(*raw.get(i + 1)?).to_digit(16)? as u8;
            byte = (hi << 4) | lo;
            i += 2;
            if byte == b'/' {
                return None;
            }
        } else if matches!(byte, b'?' | b'#') {
            return None;
        }
        if byte < 32 || byte == 127 || matches!(byte, b'\\' | b':') || path.len() >= max {
            return None;
        }
        path.push(byte);
    }
    let path = String::from_utf8(path).ok()?;
    if path[1..]
        .split('/')
        .any(|s| matches!(s, "" | "." | "..") || (cfg!(windows) && windows_special_component(s)))
    {
        return None;
    }
    Some(path)
}
// Win32 filename aliases can resolve to device names or erase trailing
// dots/spaces. They are not regular mounted media paths.
fn windows_special_component(s: &str) -> bool {
    if s.ends_with(['.', ' ']) {
        return true;
    }
    let stem = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(
            &stem[3..],
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
        )
}
impl Wave {
    fn open(fs: &Files, fd: i32, offset: i64, length: i64) -> Option<Self> {
        let base = u64::try_from(offset).ok()?;
        let record = fs.record(fd).ok()?;
        Self::from_record(fs, record, base, length)
    }

    /// Java String path or file URI, resolved once through the guest mount.
    /// Preserve literal percent signs and URI punctuation in ordinary paths.
    pub(crate) fn open_java(fs: &Files, path: &str, vorbis: Option<DecoderApi>) -> Option<Self> {
        if path.len() > fs.max_path as usize * 3 {
            return None;
        }
        let uri = if path.starts_with('/') {
            let mut uri = String::from("file://");
            for b in path.bytes() {
                if matches!(b, b'%' | b'?' | b'#') {
                    use std::fmt::Write;
                    write!(uri, "%{b:02X}").ok()?;
                } else if b.is_ascii() {
                    uri.push(char::from(b));
                } else {
                    use std::fmt::Write;
                    write!(uri, "%{b:02X}").ok()?;
                }
            }
            uri
        } else {
            path.to_owned()
        };
        let rec = Self::uri_record(fs, uri.as_bytes())?;
        Self::java_record(fs, rec, 0, -1, vorbis)
    }
    pub(crate) fn open_java_descriptor(
        fs: &Files,
        fd: &super::java_asset::JavaDescriptor,
        offset: u64,
        length: u64,
        vorbis: Option<DecoderApi>,
    ) -> Option<Self> {
        if length > fd.length.checked_sub(offset)? {
            return None;
        }
        Self::java_record(
            fs,
            fd.record.clone()?,
            offset,
            length.try_into().ok()?,
            vorbis,
        )
    }
    fn java_record(
        fs: &Files,
        rec: Record,
        base: u64,
        length: i64,
        vorbis: Option<DecoderApi>,
    ) -> Option<Self> {
        let result = Self::detected_record(fs, rec, base, length, vorbis, opensl::ALL)?;
        // Java AudioTrack-backed transport consumes signed PCM16 only.
        (result.info.bits == 16 && result.info.is_float == 0).then_some(result)
    }
    fn detected_record(
        fs: &Files,
        rec: Record,
        base: u64,
        length: i64,
        vorbis: Option<DecoderApi>,
        allowed: u8,
    ) -> Option<Self> {
        if Self::extent(fs, &rec, base, length)? < 4 {
            return None;
        }
        let mut magic = [0; 4];
        read_at(lock(&rec).disk().ok()?, base, &mut magic)?;
        // The descriptor or path was resolved once, before selection. Never
        // reopen a numeric fd between sniffing and retention by its decoder.
        match &magic {
            b"RIFF" if allowed & opensl::WAV != 0 => Self::from_record(fs, rec, base, length),
            b"OggS" if allowed & opensl::OGG != 0 => {
                Self::from_vorbis(fs, rec, base, length, vorbis?)
            }
            b"RIFF" | b"OggS" => None,
            _ if allowed & opensl::MP3 != 0 => Self::from_mp3(fs, rec, base, length),
            _ => None,
        }
    }
    pub(crate) fn info(&self) -> Info {
        self.info
    }
    fn open_uri(fs: &Files, uri: &[u8]) -> Option<Self> {
        let record = Self::uri_record(fs, uri)?;
        Self::from_record(fs, record, 0, -1)
    }

    fn uri_record(fs: &Files, uri: &[u8]) -> Option<Record> {
        let path = file_uri_path(uri, fs.max_path as usize)?;
        let loc = fs.location(&path).ok()?;
        if loc.path == "." {
            return None;
        }
        let mut options = OpenOptions::new();
        options.read(true);
        // Opening a nonregular file must not hang the audio-creating guest.
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let file = loc.mount.dir.open_with(loc.path, &options).ok()?.into_std();
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut opened = Open::new(Source::Disk(file), true, false);
        opened.mount = fs.mounts.iter().position(|m| std::ptr::eq(m, loc.mount));
        Some(Arc::new(Mutex::new(opened)))
    }

    fn extent(fs: &Files, record: &Record, base: u64, length: i64) -> Option<u64> {
        let o = lock(record);
        if !o.read || fs.mounts.get(o.mount?).is_none() {
            return None;
        }
        let file = o.disk().ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        let avail = meta.len().checked_sub(base)?;
        let extent = if length == -1 {
            avail
        } else {
            u64::try_from(length).ok()?
        };
        (extent <= avail).then_some(extent)
    }

    fn from_record(fs: &Files, record: Record, base: u64, length: i64) -> Option<Self> {
        let extent = Self::extent(fs, &record, base, length)?;
        let (info, data) = parse(lock(&record).disk().ok()?, base, extent)?;
        Some(Self {
            record,
            data,
            info,
            decoder: None,
        })
    }

    fn from_vorbis(
        fs: &Files,
        record: Record,
        base: u64,
        length: i64,
        api: vorbis::DecoderApi,
    ) -> Option<Self> {
        let extent = Self::extent(fs, &record, base, length)?;
        let (decoder, info) = vorbis::Decoder::open(record.clone(), base, extent, api)?;
        Some(Self {
            record,
            data: 0,
            info,
            decoder: Some(Decoder::Vorbis(decoder)),
        })
    }
    fn from_mp3(fs: &Files, record: Record, base: u64, length: i64) -> Option<Self> {
        let extent = Self::extent(fs, &record, base, length)?;
        let (decoded, info) = mp3::Decoded::open(record.clone(), base, extent)?;
        Some(Self {
            record,
            data: 0,
            info,
            decoder: Some(Decoder::Mp3(Arc::new(decoded))),
        })
    }
    fn read(&self, frame: u64, out: &mut [u8]) -> Option<()> {
        if out.is_empty() || out.len() > MAX_READ_BYTES {
            return None;
        }
        let bpf = u64::from(self.info.channels * self.info.bits / 8);
        let n = out.len() as u64;
        if n % bpf != 0 || frame.checked_add(n / bpf)? > self.info.frames {
            return None;
        }
        if let Some(decoder) = &self.decoder {
            return match decoder {
                Decoder::Vorbis(v) => lock(v).read(frame, out),
                Decoder::Mp3(m) => m.read(frame.checked_mul(bpf)?, out),
            };
        }
        let at = self.data.checked_add(frame.checked_mul(bpf)?)?;
        let o = lock(&self.record);
        read_at(o.disk().ok()?, at, out)
    }
}
/// # Safety
/// The host supplies its live file table and a writable info record. Returns an
/// owned file view, not an fd or data address. It must be closed exactly once.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_open_fd_v1(
    fs: *const Files,
    fd: i32,
    offset: i64,
    length: i64,
    info: *mut Info,
) -> *mut Wave {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(fs), Some(info)) = (unsafe { fs.as_ref() }, unsafe { info.as_mut() }) else {
            return std::ptr::null_mut();
        };
        *info = Info::default();
        let Some(w) = Wave::open(fs, fd, offset, length) else {
            return std::ptr::null_mut();
        };
        *info = w.info;
        Box::into_raw(Box::new(w))
    }))
    .unwrap_or(std::ptr::null_mut())
}
/// # Safety
/// Caller provides a live file table, readable URI bytes, and writable info.
/// The returned view retains the opened guest-mount file independently.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_open_uri_v1(
    fs: *const Files,
    bytes: *const u8,
    n: usize,
    info: *mut Info,
) -> *mut Wave {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(fs), Some(info)) = (unsafe { fs.as_ref() }, unsafe { info.as_mut() }) else {
            return std::ptr::null_mut();
        };
        *info = Info::default();
        if bytes.is_null() || n == 0 || n > 16_384 {
            return std::ptr::null_mut();
        }
        let uri = unsafe { std::slice::from_raw_parts(bytes, n) };
        let Some(w) = Wave::open_uri(fs, uri) else {
            return std::ptr::null_mut();
        };
        *info = w.info;
        Box::into_raw(Box::new(w))
    }))
    .unwrap_or(std::ptr::null_mut())
}
/// # Safety
/// Host supplies a live bounded decoder vtable, file table and output info.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_open_vorbis_fd_v1(
    fs: *const Files,
    fd: i32,
    base: i64,
    length: i64,
    api: *const vorbis::DecoderApi,
    info: *mut Info,
) -> *mut Wave {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(fs), Some(api), Some(info)) =
            (unsafe { fs.as_ref() }, unsafe { api.as_ref() }, unsafe {
                info.as_mut()
            })
        else {
            return std::ptr::null_mut();
        };
        *info = Info::default();
        let (Ok(record), Ok(base)) = (fs.record(fd), u64::try_from(base)) else {
            return std::ptr::null_mut();
        };
        let Some(w) = Wave::from_vorbis(fs, record, base, length, *api) else {
            return std::ptr::null_mut();
        };
        *info = w.info;
        Box::into_raw(Box::new(w))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// Host supplies a live file table and decoder vtable, readable bounded URI
/// bytes, and writable output info. Returned media retains the mounted file.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_open_vorbis_uri_v1(
    fs: *const Files,
    bytes: *const u8,
    n: usize,
    api: *const vorbis::DecoderApi,
    info: *mut Info,
) -> *mut Wave {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(fs), Some(api), Some(info)) =
            (unsafe { fs.as_ref() }, unsafe { api.as_ref() }, unsafe {
                info.as_mut()
            })
        else {
            return std::ptr::null_mut();
        };
        *info = Info::default();
        if bytes.is_null() || n == 0 || n > 16_384 {
            return std::ptr::null_mut();
        }
        let uri = unsafe { std::slice::from_raw_parts(bytes, n) };
        let Some(record) = Wave::uri_record(fs, uri) else {
            return std::ptr::null_mut();
        };
        let Some(w) = Wave::from_vorbis(fs, record, 0, -1, *api) else {
            return std::ptr::null_mut();
        };
        *info = w.info;
        Box::into_raw(Box::new(w))
    }))
    .unwrap_or(std::ptr::null_mut())
}
/// # Safety
/// Host supplies a live file table and writable info, as for WAV/Vorbis. The
/// returned view owns a bounded decoded MP3 cache within the mounted extent.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_open_mp3_fd_v1(
    fs: *const Files,
    fd: i32,
    base: i64,
    length: i64,
    info: *mut Info,
) -> *mut Wave {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(fs), Some(info)) = (unsafe { fs.as_ref() }, unsafe { info.as_mut() }) else {
            return std::ptr::null_mut();
        };
        *info = Info::default();
        let (Ok(record), Ok(base)) = (fs.record(fd), u64::try_from(base)) else {
            return std::ptr::null_mut();
        };
        let Some(w) = Wave::from_mp3(fs, record, base, length) else {
            return std::ptr::null_mut();
        };
        *info = w.info;
        Box::into_raw(Box::new(w))
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// Host supplies its live file table, bounded readable URI bytes and writable
/// info. Only explicit guest-mounted regular files are admitted.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_open_mp3_uri_v1(
    fs: *const Files,
    bytes: *const u8,
    n: usize,
    info: *mut Info,
) -> *mut Wave {
    catch_unwind(AssertUnwindSafe(|| {
        let (Some(fs), Some(info)) = (unsafe { fs.as_ref() }, unsafe { info.as_mut() }) else {
            return std::ptr::null_mut();
        };
        *info = Info::default();
        if bytes.is_null() || n == 0 || n > 16_384 {
            return std::ptr::null_mut();
        }
        let uri = unsafe { std::slice::from_raw_parts(bytes, n) };
        let Some(record) = Wave::uri_record(fs, uri) else {
            return std::ptr::null_mut();
        };
        let Some(w) = Wave::from_mp3(fs, record, 0, -1) else {
            return std::ptr::null_mut();
        };
        *info = w.info;
        Box::into_raw(Box::new(w))
    }))
    .unwrap_or(std::ptr::null_mut())
}
/// # Safety
/// Host holds the view for the entire read and provides a writable host buffer.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_read_v1(
    w: *const Wave,
    frame: u64,
    data: *mut u8,
    n: usize,
) -> i32 {
    if data.is_null() || n == 0 || n > MAX_READ_BYTES {
        return 0;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let Some(w) = (unsafe { w.as_ref() }) else {
            return 0;
        };
        w.read(frame, unsafe { std::slice::from_raw_parts_mut(data, n) })
            .is_some() as i32
    }))
    .unwrap_or(0)
}
/// # Safety
/// The caller owns the view and has stopped all readers before closing.
#[no_mangle]
pub unsafe extern "C" fn armr_wave_close_v1(w: *mut Wave) {
    if !w.is_null() {
        drop(unsafe { Box::from_raw(w) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::Open;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    pub(super) fn wav(ch: u16, rate: u32, data: &[u8]) -> Vec<u8> {
        let mut v = b"RIFF".to_vec();
        v.extend((36u32 + data.len() as u32).to_le_bytes());
        v.extend(b"WAVEfmt ");
        v.extend(16u32.to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend(ch.to_le_bytes());
        v.extend(rate.to_le_bytes());
        v.extend((rate * u32::from(ch) * 2).to_le_bytes());
        v.extend((ch * 2).to_le_bytes());
        v.extend(16u16.to_le_bytes());
        v.extend(b"data");
        v.extend((data.len() as u32).to_le_bytes());
        v.extend(data);
        v
    }
    pub(super) struct Tmp(std::path::PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    pub(super) fn install(fs: &Files, blob: &[u8]) -> (Tmp, i32) {
        let path = std::env::temp_dir().join(format!(
            "armr-wav-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        f.write_all(blob).unwrap();
        f.seek(SeekFrom::Start(3)).unwrap();
        let mut opened = Open::new(Source::Disk(f), true, false);
        opened.mount = Some(0);
        let fd = lock(&fs.table).add(opened).unwrap() as i32;
        (Tmp(path), fd)
    }
    #[test]
    fn uri_decoding_is_bounded_and_does_not_reinterpret_path_syntax() {
        assert_eq!(
            file_uri_path(b"file:///snd/na%C3%AFve%20%252e.wav", 64).as_deref(),
            Some("/snd/naïve %2e.wav")
        );
        assert!(file_uri_path(b"file:///snd/123.wav", 3).is_none());
        for uri in [
            "https://host/snd/a.wav",
            "file://host/snd/a.wav",
            "file:////snd/a.wav",
            "file:///snd/%2e%2e/a.wav",
            "file:///snd/%2fa.wav",
            "file:///snd/%5ca.wav",
            "file:///snd/%00a.wav",
            "file:///snd/%ff.wav",
            "file:///snd/a.wav?q=1",
            "file:///snd/a.wav#part",
            "file:///snd/%",
        ] {
            assert!(file_uri_path(uri.as_bytes(), 64).is_none(), "{uri}");
        }
        assert!(windows_special_component("con.wav"));
        assert!(windows_special_component("COM¹.wav"));
        assert!(windows_special_component("folder.. "));
        assert!(!windows_special_component("comic.wav"));
    }
    #[test]
    fn isolated_fd_region_keeps_cursor_and_survives_close_and_reuse() {
        let mut fs = Files::new(65536, 255);
        fs.mount("/wave-fixtures", &std::env::temp_dir(), false);
        let pcm = [1, 2, 3, 4, 5, 6, 7, 8];
        let w = wav(2, 48000, &pcm);
        let (path, fd) = install(&fs, &[b"PREFIX!", w.as_slice(), b"TAIL"].concat());
        assert!(Wave::open(&fs, fd, -1, -1).is_none());
        assert!(Wave::open(&fs, fd, 7, -2).is_none());
        assert!(Wave::open(&fs, fd, 7, (w.len() - 1) as i64).is_none());
        assert!(Wave::open(&fs, fd, 7, 500).is_none());
        let view = Wave::open(&fs, fd, 7, w.len() as i64).unwrap();
        assert_eq!(
            (view.info.frames, view.info.channels, view.info.sample_rate),
            (2, 2, 48000)
        );
        let r = fs.record(fd).unwrap();
        assert_eq!(lock(&r).disk().unwrap().stream_position().unwrap(), 3);
        let mut b = [0u8; 4];
        view.read(1, &mut b).unwrap();
        assert_eq!(b, [5, 6, 7, 8]);
        assert!(
            view.read(2, &mut b).is_none()
                && view.read(u64::MAX, &mut b).is_none()
                && view.read(0, &mut b[..3]).is_none()
        );
        lock(&fs.table).fds.remove(&fd);
        let (other_path, new_fd) = install(&fs, &wav(1, 8000, &[9, 9]));
        assert_eq!(new_fd, fd);
        assert_eq!(Wave::open(&fs, new_fd, 0, -1).unwrap().info.channels, 1);
        view.read(0, &mut b).unwrap();
        assert_eq!(b, [1, 2, 3, 4]);
        assert_eq!(lock(&r).disk().unwrap().stream_position().unwrap(), 3);
        drop((view, r, fs));
        drop((path, other_path));
    }
    #[test]
    fn rejects_unscoped_special_unreadable_and_malformed_audio() {
        let mut fs = Files::new(65536, 255);
        fs.mount("/wave-fixtures", &std::env::temp_dir(), false);
        let (path, fd) = install(&fs, &wav(2, 48000, &[1, 2, 3, 4]));
        let rec = fs.record(fd).unwrap();
        {
            let mut o = lock(&rec);
            o.read = false;
            assert!(o.mount.is_some());
        }
        assert!(Wave::open(&fs, fd, 0, -1).is_none());
        {
            let mut o = lock(&rec);
            o.read = true;
            o.mount = None;
        }
        assert!(Wave::open(&fs, fd, 0, -1).is_none());
        assert!(Wave::open(&fs, -1, 0, -1).is_none());
        let fake = lock(&fs.table)
            .add(Open::new(Source::Random, true, false))
            .unwrap() as i32;
        assert!(Wave::open(&fs, fake, 0, -1).is_none());
        let mut pads = Vec::new();
        for (index, bytes) in [
            (0, &b"NOPE"[..]),
            (16, &[9, 0, 0, 0]),
            (20, &[99, 0]),
            (22, &[0, 0]),
            (24, &[0, 0, 0, 0]),
            (28, &[0, 0, 0, 0]),
            (32, &[0, 0]),
            (34, &[0, 0]),
            (40, &[32, 0, 0, 0]),
        ] {
            let mut bad = wav(2, 48000, &[1, 2, 3, 4]);
            bad[index..index + bytes.len()].copy_from_slice(bytes);
            let (p, id) = install(&fs, &bad);
            pads.push(p);
            assert!(Wave::open(&fs, id, 0, -1).is_none());
        }
        drop((rec, fs));
        drop((path, pads));
    }
}
