//! Guest PCM layouts and their conversion to interleaved `f32` samples.
//!
//! The layouts mirror what Android's OpenSL ES `SLDataFormat_PCM` and
//! `SLAndroidDataFormat_PCM_EX` can describe: 8-bit unsigned, 16/24/32-bit
//! signed integer and 32-bit float, little or big endian, in a container that
//! may be wider than the valid bits (for example 24 valid bits in a 32-bit
//! container).

/// How each sample is stored in the guest buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleKind {
    /// Unsigned integer, midpoint 2^(bits-1). Android's 8-bit PCM.
    Unsigned,
    /// Two's complement signed integer.
    Signed,
    /// IEEE 754 binary32. Only valid with a 32-bit container.
    Float,
}

/// A validated description of one guest PCM stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmLayout {
    pub sample_rate: u32,
    pub channels: u16,
    /// Bytes per sample container: 1, 2, 3 or 4.
    pub container_bytes: u8,
    /// Valid bits inside the container (left-justified, as on Android).
    pub valid_bits: u8,
    pub kind: SampleKind,
    pub big_endian: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatError {
    SampleRate,
    Channels,
    Container,
    ValidBits,
    FloatContainer,
}

impl core::fmt::Display for FormatError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::SampleRate => "sample rate must be 1000..=768000 Hz",
            Self::Channels => "channel count must be 1..=8",
            Self::Container => "sample container must be 8, 16, 24 or 32 bits",
            Self::ValidBits => "valid bits must be 1..=container bits",
            Self::FloatContainer => "float samples need a 32-bit container",
        })
    }
}

impl PcmLayout {
    pub fn new(
        sample_rate: u32,
        channels: u32,
        container_bits: u32,
        valid_bits: u32,
        kind: SampleKind,
        big_endian: bool,
    ) -> Result<Self, FormatError> {
        if !(1000..=768_000).contains(&sample_rate) {
            return Err(FormatError::SampleRate);
        }
        if !(1..=8).contains(&channels) {
            return Err(FormatError::Channels);
        }
        if !matches!(container_bits, 8 | 16 | 24 | 32) {
            return Err(FormatError::Container);
        }
        if valid_bits == 0 || valid_bits > container_bits {
            return Err(FormatError::ValidBits);
        }
        if kind == SampleKind::Float && container_bits != 32 {
            return Err(FormatError::FloatContainer);
        }
        Ok(Self {
            sample_rate,
            channels: channels as u16,
            container_bytes: (container_bits / 8) as u8,
            valid_bits: valid_bits as u8,
            kind,
            big_endian,
        })
    }

    pub fn bytes_per_frame(&self) -> usize {
        self.channels as usize * self.container_bytes as usize
    }

    /// Appends every complete frame in `bytes` to `out` as `f32` in
    /// `-1.0..=1.0`. Returns the number of frames decoded. A trailing partial
    /// frame is ignored; callers validate that buffers are frame-aligned.
    pub fn decode_into(&self, bytes: &[u8], out: &mut Vec<f32>) -> usize {
        let width = self.container_bytes as usize;
        let frames = bytes.len() / self.bytes_per_frame();
        let samples = frames * self.channels as usize;
        out.reserve(samples);
        for chunk in bytes[..samples * width].chunks_exact(width) {
            out.push(self.decode_sample(chunk));
        }
        frames
    }

    fn decode_sample(&self, chunk: &[u8]) -> f32 {
        // Assemble the container as an unsigned big-endian-ordered integer.
        let mut raw: u32 = 0;
        if self.big_endian {
            for &b in chunk {
                raw = (raw << 8) | b as u32;
            }
        } else {
            for &b in chunk.iter().rev() {
                raw = (raw << 8) | b as u32;
            }
        }
        let bits = chunk.len() as u32 * 8;
        match self.kind {
            SampleKind::Float => {
                let v = f32::from_bits(raw);
                if v.is_finite() {
                    v.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            }
            SampleKind::Signed => {
                // Sign-extend the full container, then scale. Valid bits are
                // left-justified, so the container's full scale is correct.
                let shift = 32 - bits;
                let signed = ((raw << shift) as i32) as f64;
                (signed / 2147483648.0) as f32
            }
            SampleKind::Unsigned => {
                let shift = 32 - bits;
                let centered = (raw << shift) as i64 - 0x8000_0000;
                (centered as f64 / 2147483648.0) as f32
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(bits: u32, kind: SampleKind, be: bool) -> PcmLayout {
        PcmLayout::new(48_000, 1, bits, bits, kind, be).unwrap()
    }

    #[test]
    fn s16_little_endian_full_scale() {
        let l = layout(16, SampleKind::Signed, false);
        let mut out = Vec::new();
        let bytes = [0x00, 0x80, 0xff, 0x7f, 0x00, 0x00, 0x00, 0x40];
        assert_eq!(l.decode_into(&bytes, &mut out), 4);
        assert_eq!(out[0], -1.0);
        assert!((out[1] - 0.99997).abs() < 1e-4);
        assert_eq!(out[2], 0.0);
        assert_eq!(out[3], 0.5);
    }

    #[test]
    fn u8_is_unsigned_midpoint() {
        let l = layout(8, SampleKind::Unsigned, false);
        let mut out = Vec::new();
        l.decode_into(&[0x80, 0x00, 0xff], &mut out);
        assert_eq!(out[0], 0.0);
        assert_eq!(out[1], -1.0);
        assert!(out[2] > 0.99);
    }

    #[test]
    fn s24_packed_and_big_endian() {
        let le = layout(24, SampleKind::Signed, false);
        let be = layout(24, SampleKind::Signed, true);
        let mut a = Vec::new();
        let mut b = Vec::new();
        le.decode_into(&[0x00, 0x00, 0xc0], &mut a); // -0.5
        be.decode_into(&[0xc0, 0x00, 0x00], &mut b);
        assert_eq!(a, vec![-0.5]);
        assert_eq!(b, vec![-0.5]);
    }

    #[test]
    fn float_is_clamped_and_nan_is_silence() {
        let l = layout(32, SampleKind::Float, false);
        let mut bytes = Vec::new();
        for v in [0.25f32, 3.0, f32::NAN] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let mut out = Vec::new();
        l.decode_into(&bytes, &mut out);
        assert_eq!(out, vec![0.25, 1.0, 0.0]);
    }

    #[test]
    fn partial_trailing_frame_is_ignored() {
        let l = PcmLayout::new(44_100, 2, 16, 16, SampleKind::Signed, false).unwrap();
        let mut out = Vec::new();
        assert_eq!(l.decode_into(&[0; 6], &mut out), 1);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn invalid_layouts_are_rejected() {
        use SampleKind::*;
        assert_eq!(
            PcmLayout::new(0, 1, 16, 16, Signed, false),
            Err(FormatError::SampleRate)
        );
        assert_eq!(
            PcmLayout::new(8000, 0, 16, 16, Signed, false),
            Err(FormatError::Channels)
        );
        assert_eq!(
            PcmLayout::new(8000, 2, 12, 12, Signed, false),
            Err(FormatError::Container)
        );
        assert_eq!(
            PcmLayout::new(8000, 2, 16, 17, Signed, false),
            Err(FormatError::ValidBits)
        );
        assert_eq!(
            PcmLayout::new(8000, 2, 16, 16, Float, false),
            Err(FormatError::FloatContainer)
        );
    }
}
