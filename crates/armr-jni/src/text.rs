//! JNI modified UTF-8 is defined over Java UTF-16 **code units**, not only
//! Unicode scalar values. The baseline also accepts normal four-byte UTF-8
//! on input; output is always canonical JNI (six bytes for a surrogate pair).
pub const MAX_UTF16_UNITS: usize = 4096;
pub const MAX_NEW_STRING_UTF_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    TooLong,
    InvalidEncoding,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JavaString(Vec<u16>);

impl JavaString {
    pub fn from_units(units: &[u16]) -> Result<Self, TextError> {
        if units.len() > MAX_UTF16_UNITS {
            return Err(TextError::TooLong);
        }
        Ok(Self(units.to_vec()))
    }

    /// Input excludes the C terminator; embedded literal zero is invalid.
    pub fn from_modified_utf8(bytes: &[u8]) -> Result<Self, TextError> {
        if bytes.len() > MAX_NEW_STRING_UTF_BYTES {
            return Err(TextError::TooLong);
        }
        Self::from_storage(bytes)
    }

    /// A NewString input can contain 4096 UTF-16 units. Its canonical
    /// representation may therefore exceed the NewStringUTF input limit.
    pub fn from_storage(bytes: &[u8]) -> Result<Self, TextError> {
        if bytes.len() > 3 * MAX_UTF16_UNITS {
            return Err(TextError::TooLong);
        }
        let mut units = Vec::with_capacity(bytes.len().min(MAX_UTF16_UNITS));
        let mut it = bytes.iter().copied();
        while let Some(head) = it.next() {
            let (mut cp, tail, minimum) = match head {
                1..=0x7f => (u32::from(head), 0, 1),
                0xc0..=0xdf => (u32::from(head & 0x1f), 1, 0x80),
                0xe0..=0xef => (u32::from(head & 0xf), 2, 0x800),
                0xf0..=0xf4 => (u32::from(head & 7), 3, 0x10000),
                _ => return Err(TextError::InvalidEncoding),
            };
            for _ in 0..tail {
                let next = it
                    .next()
                    .filter(|b| b & 0xc0 == 0x80)
                    .ok_or(TextError::InvalidEncoding)?;
                cp = (cp << 6) | u32::from(next & 63);
            }
            if (cp < minimum && !(cp == 0 && head == 0xc0)) || cp > 0x10ffff {
                return Err(TextError::InvalidEncoding);
            }
            if cp <= 0xffff {
                units.push(cp as u16);
            } else {
                let shifted = cp - 0x10000;
                units.push((0xd800 + (shifted >> 10)) as u16);
                units.push((0xdc00 + (shifted & 1023)) as u16);
            }
            if units.len() > MAX_UTF16_UNITS {
                return Err(TextError::TooLong);
            }
        }
        Ok(Self(units))
    }

    pub(crate) fn storage_bytes(&self) -> usize {
        self.0.capacity() * std::mem::size_of::<u16>()
    }
    pub fn units(&self) -> &[u16] {
        &self.0
    }

    /// JNI GetStringUTFLength does not allocate or encode a temporary buffer.
    pub fn modified_utf8_len(&self) -> usize {
        self.0
            .iter()
            .map(|u| match *u {
                1..=0x7f => 1,
                0..=0x7ff => 2,
                _ => 3,
            })
            .sum()
    }

    /// Does not append a terminator; GetStringUTFLength excludes it.
    pub fn modified_utf8(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.modified_utf8_len());
        for &u in &self.0 {
            match u {
                0 => bytes.extend_from_slice(&[0xc0, 0x80]),
                1..=127 => bytes.push(u as u8),
                128..=2047 => {
                    bytes.extend_from_slice(&[(0xc0 | (u >> 6)) as u8, (0x80 | (u & 63)) as u8])
                }
                _ => bytes.extend_from_slice(&[
                    (0xe0 | (u >> 12)) as u8,
                    (0x80 | ((u >> 6) & 63)) as u8,
                    (0x80 | (u & 63)) as u8,
                ]),
            }
        }
        bytes
    }
}

#[test]
fn canonical_storage_limit_is_measured_in_utf16_units() {
    let original = JavaString::from_units(&[0x4e2d; MAX_UTF16_UNITS]).unwrap();
    let encoded = original.modified_utf8();
    assert_eq!(JavaString::from_storage(&encoded), Ok(original));
    assert_eq!(
        JavaString::from_modified_utf8(&encoded),
        Err(TextError::TooLong)
    );
    assert_eq!(
        JavaString::from_storage(&[b'a'; MAX_UTF16_UNITS + 1]),
        Err(TextError::TooLong)
    );
}
