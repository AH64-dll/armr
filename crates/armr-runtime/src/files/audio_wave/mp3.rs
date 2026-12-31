//! Read mounted MP3 once, with a bounded PCM cache. The mixer never decodes,
//! allocates, seeks a file or depends on MPEG bit-reservoir preroll.
use super::{lock, read_at, Info, Record};
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::atomic::{AtomicUsize, Ordering},
};
use symphonia_bundle_mp3::{MpaDecoder, MpaReader};
use symphonia_core::{
    codecs::audio::{well_known::CODEC_ID_MP3, AudioDecoder, AudioDecoderOptions},
    formats::{FormatOptions, FormatReader},
    io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions},
};

const MAX_COMPRESSED: u64 = 16 * 1024 * 1024;
const MAX_DECODED: usize = 64 * 1024 * 1024;
const MAX_ALL_DECODED: usize = 128 * 1024 * 1024;
const PAGE: usize = 64 * 1024;
static TOTAL_RESERVED: AtomicUsize = AtomicUsize::new(0);

/// Sequential source with no duration guess from an assumed constant bitrate.
struct Region {
    record: Record,
    base: u64,
    len: u64,
    at: u64,
}
impl Read for Region {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = out.len().min((self.len - self.at) as usize);
        if n == 0 {
            return Ok(0);
        }
        let record = lock(&self.record);
        let file = record.disk().map_err(|_| io::ErrorKind::InvalidData)?;
        read_at(file, self.base + self.at, &mut out[..n]).ok_or(io::ErrorKind::InvalidData)?;
        self.at += n as u64;
        Ok(n)
    }
}
impl Seek for Region {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
impl MediaSource for Region {
    fn is_seekable(&self) -> bool {
        false
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// Skip an optional bounded metadata tag without parsing/allocating metadata.
/// Require MPEG Layer III at the actual stream start, not a coincidental sync
/// hidden in an arbitrary archive. ID3v2 sizes are sync-safe.
fn audio_start(record: &Record, base: u64, length: u64) -> Option<u64> {
    if !(10..=MAX_COMPRESSED).contains(&length) {
        return None;
    }
    let rec = lock(record);
    let file = rec.disk().ok()?;
    let mut first = [0u8; 10];
    read_at(file, base, &mut first)?;
    let mut skip = 0;
    if &first[..3] == b"ID3" {
        let version = first[3];
        if !(2..=4).contains(&version) || first[6..].iter().any(|&b| b >= 128) {
            return None;
        }
        let size = first[6..]
            .iter()
            .fold(0u64, |total, &b| (total << 7) | u64::from(b));
        let footer = if version == 4 && first[5] & 0x10 != 0 {
            10
        } else {
            0
        };
        skip = 10 + size + footer;
        if length.checked_sub(skip)? < 4 {
            return None;
        }
        read_at(file, base.checked_add(skip)?, &mut first[..4])?;
    }
    // MPEG sync, valid MPEG version, Layer III, legal bitrate/rate indices.
    if first[0] != 0xff
        || first[1] & 0xe0 != 0xe0
        || (first[1] >> 3) & 3 == 1
        || (first[1] >> 1) & 3 != 1
        || matches!(first[2] >> 4, 0 | 15)
        || (first[2] >> 2) & 3 == 3
    {
        return None;
    }
    Some(skip)
}

/// PCM16 little-endian, immutable once published. Reservation follows the
/// last shared owner; no guest can accumulate an unbounded decoded cache.
#[derive(Default)]
pub struct Decoded {
    pages: Vec<Vec<u8>>,
    len: usize,
    reserved: usize,
}
impl Drop for Decoded {
    fn drop(&mut self) {
        self.pages.clear();
        TOTAL_RESERVED.fetch_sub(self.reserved, Ordering::Relaxed);
    }
}
impl Decoded {
    fn append(&mut self, mut input: &[u8]) -> Option<()> {
        if self.len.checked_add(input.len())? > MAX_DECODED {
            return None;
        }
        while !input.is_empty() {
            let offset = self.len % PAGE;
            if offset == 0 {
                self.pages.try_reserve(1).ok()?;
                TOTAL_RESERVED
                    .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                        n.checked_add(PAGE).filter(|&n| n <= MAX_ALL_DECODED)
                    })
                    .ok()?;
                let mut page = Vec::new();
                if page.try_reserve_exact(PAGE).is_err() {
                    TOTAL_RESERVED.fetch_sub(PAGE, Ordering::Relaxed);
                    return None;
                }
                page.resize(PAGE, 0);
                self.pages.push(page);
                self.reserved += PAGE;
            }
            let count = input.len().min(PAGE - offset);
            self.pages.last_mut()?[offset..offset + count].copy_from_slice(&input[..count]);
            input = &input[count..];
            self.len += count;
        }
        Some(())
    }

    pub fn open(record: Record, base: u64, length: u64) -> Option<(Self, Info)> {
        let skip = audio_start(&record, base, length)?;
        let src = Region {
            record,
            base: base.checked_add(skip)?,
            len: length - skip,
            at: 0,
        };
        let stream = MediaSourceStream::new(Box::new(src), MediaSourceStreamOptions::default());
        let mut reader = MpaReader::try_new(stream, FormatOptions::default()).ok()?;
        let track = reader.tracks().first()?;
        let params = track.codec_params.as_ref()?.audio()?;
        if params.codec != CODEC_ID_MP3 {
            return None;
        }
        let rate = params.sample_rate?;
        let channels = params.channels.as_ref()?.count();
        if !(8_000..=48_000).contains(&rate) || !(1..=2).contains(&channels) {
            return None;
        }
        let expected = track.num_frames;
        if expected.is_some_and(|n| n > (MAX_DECODED / (2 * channels)) as u64) {
            return None;
        }
        let mut decoder = MpaDecoder::try_new(params, &AudioDecoderOptions::default()).ok()?;
        let mut decoded = Self::default();
        let mut samples = [0f32; 1152 * 2];
        let mut bytes = [0u8; 1152 * 2 * 2];
        while let Some(packet) = reader.next_packet().ok()? {
            let pcm = decoder.decode(&packet).ok()?;
            if pcm.num_planes() != channels || pcm.spec().rate() != rate || pcm.frames() > 1152 {
                return None;
            }
            let n = pcm.frames().checked_mul(channels)?;
            pcm.copy_to_slice_interleaved(&mut samples[..n]);
            let out = &mut bytes[..n.checked_mul(2)?];
            for (&sample, dst) in samples[..n].iter().zip(out.chunks_exact_mut(2)) {
                if !sample.is_finite() {
                    return None;
                }
                let sample = (sample * 32768.).round().clamp(-32768., 32767.) as i16;
                dst.copy_from_slice(&sample.to_le_bytes());
            }
            decoded.append(out)?;
        }
        if decoded.len == 0 {
            return None;
        }
        let frames = (decoded.len / (channels * 2)) as u64;
        // For a non-seekable stream, the optional frame count is a genuine
        // Xing/Info/VBRI declaration, not a file-size/bitrate estimate.
        if expected.is_some_and(|n| n != frames) {
            return None;
        }
        let info = Info {
            sample_rate: rate,
            channels: channels as u32,
            bits: 16,
            is_float: 0,
            frames,
        };
        Some((decoded, info))
    }

    pub fn read(&self, byte: u64, mut out: &mut [u8]) -> Option<()> {
        let mut at = usize::try_from(byte).ok()?;
        if at.checked_add(out.len())? > self.len {
            return None;
        }
        while !out.is_empty() {
            let offset = at % PAGE;
            let count = out.len().min(PAGE - offset);
            out[..count].copy_from_slice(&self.pages.get(at / PAGE)?[offset..offset + count]);
            out = &mut out[count..];
            at += count;
        }
        Some(())
    }
}
