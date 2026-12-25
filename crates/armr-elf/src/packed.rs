//! APS2 decoder: checked signed delta accumulators and bounded groups.
//! Android bionic's linker_reloc_iterators.h is the wire-format reference.
use super::{Error, Result};
fn signed(input: &mut &[u8]) -> Result<i64> {
    let mut value = 0u64;
    for i in 0..10 {
        let (&byte, rest) = input.split_first().ok_or(Error::Truncated)?;
        *input = rest;
        if i == 9 && !matches!(byte, 0 | 0x7f) {
            return Err(Error::Overflow);
        }
        value |= u64::from(byte & 127) << (7 * i);
        if byte & 128 == 0 {
            if i < 9 && byte & 64 != 0 {
                value |= u64::MAX << (7 * (i + 1));
            }
            return Ok(value as i64);
        }
    }
    Err(Error::Overflow)
}
pub(super) fn decode(
    mut data: &[u8],
    mut emit: impl FnMut(u64, u64, i64) -> Result<()>,
) -> Result<()> {
    data = data.strip_prefix(b"APS2").ok_or(Error::Relocation)?;
    let mut count = u64::try_from(signed(&mut data)?).map_err(|_| Error::Relocation)?;
    if count > 1 << 20 {
        return Err(Error::Limit);
    }
    let mut offset = u64::try_from(signed(&mut data)?).map_err(|_| Error::Relocation)?;
    let mut addend = 0i64;
    while count != 0 {
        let n = u64::try_from(signed(&mut data)?).map_err(|_| Error::Relocation)?;
        let flags = signed(&mut data)?;
        if n == 0 || n > count || !(0..=15).contains(&flags) || flags & 4 != 0 && flags & 8 == 0 {
            return Err(Error::Relocation);
        }
        let delta = if flags & 2 != 0 {
            signed(&mut data)?
        } else {
            0
        };
        let info = if flags & 1 != 0 {
            signed(&mut data)? as u64
        } else {
            0
        };
        if flags & 8 == 0 {
            addend = 0;
        }
        if flags & 12 == 12 {
            addend = addend
                .checked_add(signed(&mut data)?)
                .ok_or(Error::Overflow)?;
        }
        for _ in 0..n {
            offset = offset
                .checked_add_signed(if flags & 2 != 0 {
                    delta
                } else {
                    signed(&mut data)?
                })
                .ok_or(Error::Overflow)?;
            let word = if flags & 1 != 0 {
                info
            } else {
                signed(&mut data)? as u64
            };
            if flags & 12 == 8 {
                addend = addend
                    .checked_add(signed(&mut data)?)
                    .ok_or(Error::Overflow)?;
            }
            emit(offset, word, addend)?;
        }
        count -= n;
    }
    // Linkers may pad to section alignment with NULs only.
    if data.iter().any(|&b| b != 0) {
        return Err(Error::Relocation);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouped_order_and_signed_addend() {
        let mut data = b"APS2".to_vec();
        // Four slots; group1 has group offset=8, info=1027, addend=-1. Group2 resets addend.
        data.extend([4, 0, 2, 15, 8, 0x83, 8, 0x7f, 2, 3, 8, 0x83, 8]);
        let mut out = vec![];
        decode(&data, |o, i, a| {
            out.push((o, i, a));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            out,
            [(8, 1027, -1), (16, 1027, -1), (24, 1027, 0), (32, 1027, 0)]
        );
    }
    #[test]
    fn malformed_groups_never_loop() {
        for b in [
            &b"APS2\x01\x00\x00\x00"[..],
            &b"APS2\x01\x00\x02\x00"[..],
            &b"APS2\x01\x00\x01\x04"[..],
            &b"APS2\xff"[..],
        ] {
            assert!(decode(b, |_, _, _| Ok(())).is_err());
        }
        let bad = [255u8; 10];
        assert!(signed(&mut &bad[..]).is_err());
    }
}
