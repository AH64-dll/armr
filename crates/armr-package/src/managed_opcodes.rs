//! Widths of the explicitly supported executable DEX subset. Shared by code discovery and execution.
use armr_types::{ArmrError, ErrorKind, Result};
pub fn managed_instruction_width(w: u16) -> Result<usize> {
    if matches!(w as u8, 0x03 | 0x06 | 0x09) && w != u16::from(w as u8) {
        return Err(ArmrError::new(
            ErrorKind::InvalidInput,
            "DEX 32x instruction has a nonzero reserved high byte",
        ));
    }
    Ok(match w as u8 {
        0 if w == 0 => 1,
        0x01
        | 0x04
        | 0x21
        | 0x07
        | 0x27
        | 0x0a..=0x0d
        | 0x7b..=0x7e
        | 0x81
        | 0x84
        | 0x8d..=0x8f
        | 0xbb..=0xbf
        | 0xc0..=0xc5
        | 0x0e
        | 0x0f
        | 0x11
        | 0x12
        | 0x28
        | 0xb0..=0xba => 1,
        0x15
        | 0x52..=0x6d
        | 0x16
        | 0x19
        | 0x1f
        | 0x20
        | 0x22
        | 0x23
        | 0x44
        | 0x46..=0x4b
        | 0x4d..=0x51
        | 0x31
        | 0x98..=0xa5
        | 0x13
        | 0x1a
        | 0x1c
        | 0x29
        | 0x32..=0x3d
        | 0x90..=0x97
        | 0xd0..=0xe2
        | 0x02
        | 0x05
        | 0x08 => 2,
        0x18 => 5,
        0x17 | 0x14 | 0x26 | 0x2a..=0x2c | 0x03 | 0x06 | 0x09 | 0x6e..=0x72 | 0x74..=0x78 => 3,
        op => {
            return Err(ArmrError::new(
                ErrorKind::Unsupported,
                format!("unsupported managed opcode {op:#04x}"),
            ))
        }
    })
}

/// DEX tables are aligned *data* inside code_items, not instructions. Return
/// their total bounded extent so admission never reads data as a method call.
pub fn managed_item_span(code: &[u16], at: usize) -> Result<(usize, bool)> {
    let bad = || {
        ArmrError::new(
            ErrorKind::InvalidInput,
            "invalid DEX instruction or switch payload extent",
        )
    };
    let w = *code.get(at).ok_or_else(bad)?;
    let data = matches!(w, 0x0100 | 0x0200 | 0x0300);
    let width = if data {
        if at % 2 != 0 {
            return Err(bad());
        }
        let n = usize::from(*code.get(at + 1).ok_or_else(bad)?);
        match w {
            0x0100 => 4 + 2 * n,
            0x0200 => 2 + 4 * n,
            _ => {
                if !matches!(n, 1 | 2 | 4) {
                    return Err(bad());
                }
                let count = usize::from(*code.get(at + 2).ok_or_else(bad)?)
                    | (usize::from(*code.get(at + 3).ok_or_else(bad)?) << 16);
                let bytes = n.checked_mul(count).ok_or_else(bad)?;
                4usize.checked_add(bytes.div_ceil(2)).ok_or_else(bad)?
            }
        }
    } else {
        managed_instruction_width(w)?
    };
    if width > code.len() - at {
        return Err(bad());
    }
    Ok((width, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_invoke_width_is_three_words() {
        for op in 0x74u16..=0x78 {
            assert_eq!(managed_instruction_width(op).unwrap(), 3);
        }
        assert_eq!(managed_instruction_width(0x72).unwrap(), 3);
        assert!(managed_instruction_width(0x73).is_err());
        assert!(managed_instruction_width(0x79).is_err());
    }

    #[test]
    fn static_field_widths_match_dex_format_21c() {
        for op in 0x60u16..=0x6d {
            assert_eq!(managed_instruction_width(op).unwrap(), 2);
            assert_eq!(managed_instruction_width(0x0100 | op).unwrap(), 2);
        }
        assert_eq!(managed_item_span(&[0x60, 0x1234], 0).unwrap(), (2, false));
        assert!(managed_item_span(&[0x60], 0).is_err());
    }

    #[test]
    fn high_register_move_widths_match_dex_formats() {
        for op in [0x02u16, 0x05, 0x08] {
            assert_eq!(managed_instruction_width(op).unwrap(), 2);
        }
        for op in [0x03u16, 0x06, 0x09] {
            assert_eq!(managed_instruction_width(op).unwrap(), 3);
            assert!(managed_instruction_width(op | 0x0100).is_err());
        }
    }

    #[test]
    fn integer_shift_widths_match_dex_formats() {
        for op in 0x98u16..=0x9a {
            assert_eq!(managed_instruction_width(op).unwrap(), 2);
        }
        for op in 0xb8u16..=0xba {
            assert_eq!(managed_instruction_width(op).unwrap(), 1);
        }
        for op in 0xe0u16..=0xe2 {
            assert_eq!(managed_instruction_width(op).unwrap(), 2);
        }
    }

    #[test]
    fn integer_division_and_remainder_widths_match_dex_formats() {
        for op in [0x93u16, 0x94, 0x9e, 0x9f, 0xd3, 0xd4, 0xdb, 0xdc] {
            assert_eq!(managed_instruction_width(op).unwrap(), 2);
        }
        for op in [0xb3u16, 0xb4, 0xbe, 0xbf] {
            assert_eq!(managed_instruction_width(op).unwrap(), 1);
        }
        for op in [0x7fu16, 0x80, 0xa6, 0xaf, 0xc6, 0xcf] {
            assert!(managed_instruction_width(op).is_err());
        }
    }

    #[test]
    fn lit16_integer_widths_admit_only_supported_arithmetic() {
        for op in 0xd0u16..=0xd7 {
            assert_eq!(managed_instruction_width(op).unwrap(), 2);
            assert_eq!(managed_instruction_width(0x1f00 | op).unwrap(), 2);
        }
    }

    #[test]
    fn long_bitwise_and_shift_widths_admit_only_supported_forms() {
        for op in 0xa0u16..=0xa5 {
            assert_eq!(managed_instruction_width(op).unwrap(), 2);
        }
        for op in 0xc0u16..=0xc5 {
            assert_eq!(managed_instruction_width(op).unwrap(), 1);
        }
        for op in [0x9eu16, 0x9f] {
            assert_eq!(managed_instruction_width(op).unwrap(), 2);
        }
        for op in [0xbeu16, 0xbf] {
            assert_eq!(managed_instruction_width(op).unwrap(), 1);
        }
    }

    #[test]
    fn unary_12x_widths_are_one_word_and_float_unary_remains_unsupported() {
        for op in 0x7bu16..=0x7e {
            assert_eq!(managed_instruction_width(op).unwrap(), 1);
            assert_eq!(managed_instruction_width(op | 0x1000).unwrap(), 1);
        }
        assert!(managed_instruction_width(0x7f).is_err());
        assert!(managed_instruction_width(0x80).is_err());
    }

    #[test]
    fn item_span_rejects_short_or_truncated_input() {
        assert!(managed_item_span(&[], 0).is_err());
        assert!(managed_item_span(&[0x00], 1).is_err());
        assert!(managed_item_span(&[0x93], 0).is_err());
        assert!(managed_item_span(&[0x0100], 0).is_err());
        assert!(managed_item_span(&[0x0100, 1, 0], 0).is_err());
        assert!(managed_item_span(&[0x0200, 1, 0, 0], 0).is_err());
        assert!(managed_item_span(&[0x0300, 3, 0, 0], 0).is_err());
        assert!(managed_item_span(&[0x0300, 1, 0], 0).is_err());
        assert!(managed_item_span(&[0x00, 0x0100], 1).is_err());
    }
}
