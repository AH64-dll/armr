//! Instruction boundaries and bounded DEX integer, paired-long and control flow.
use crate::{invalid, unsupported, Value};
pub(super) use armr_package::managed_item_span as span;
use armr_types::Result;
use std::collections::BTreeMap;
fn offset(code: &[u16], at: usize) -> Option<i32> {
    let w = code[at];
    Some(match w as u8 {
        0x28 => i32::from((w >> 8) as i8),
        0x29 | 0x32..=0x3d => i32::from(code[at + 1] as i16),
        0x2a => i32::from(code[at + 1]) | (i32::from(code[at + 2]) << 16),
        _ => return None,
    })
}
pub(super) fn invoke_kind(op: u8) -> Option<u8> {
    match op {
        0x6e..=0x71 => Some(op),
        0x74..=0x77 => Some(op - 6),
        _ => None,
    }
}
pub(super) fn invoke_registers(
    op: u8,
    word: u16,
    third: u16,
    max_words: usize,
) -> Result<(u8, usize, [usize; 5])> {
    let call_op = invoke_kind(op).ok_or_else(|| invalid("not a DEX invoke opcode"))?;
    if (0x74..=0x77).contains(&op) {
        let count = usize::from(word >> 8);
        if count > 5 || count > max_words {
            return Err(invalid("invalid invoke argument frame"));
        }
        let first = usize::from(third);
        if count != 0 && first > usize::from(u16::MAX) - (count - 1) {
            return Err(invalid("invalid invoke register"));
        }
        let mut slots = [0usize; 5];
        for (i, slot) in slots.iter_mut().enumerate().take(count) {
            *slot = first + i;
        }
        return Ok((call_op, count, slots));
    }
    let count = usize::from(word >> 12);
    if count > 5 || count > max_words {
        return Err(invalid("invalid invoke argument frame"));
    }
    Ok((
        call_op,
        count,
        [
            usize::from(third & 15),
            usize::from((third >> 4) & 15),
            usize::from((third >> 8) & 15),
            usize::from(third >> 12),
            usize::from((word >> 8) & 15),
        ],
    ))
}
pub(super) fn invoke_arguments(
    regs: &[Value],
    slots: &[usize; 5],
    count: usize,
) -> Result<[Value; 5]> {
    if count > 5 {
        return Err(invalid("invalid invoke argument frame"));
    }
    let mut values = [Value::Unset; 5];
    for i in 0..count {
        values[i] = *regs
            .get(slots[i])
            .ok_or_else(|| invalid("invalid invoke register"))?;
    }
    Ok(values)
}

pub(super) struct Layout {
    jumps: Vec<Option<usize>>,
    starts: Vec<bool>,
    array_data: BTreeMap<usize, usize>,
    switches: BTreeMap<usize, Vec<(i32, usize)>>,
}
impl Layout {
    pub(super) fn new(code: &[u16]) -> Result<Self> {
        let mut starts = vec![false; code.len()];
        let mut data_starts = vec![false; code.len()];
        let mut at = 0;
        while at < code.len() {
            let (n, data) = span(code, at)?;
            starts[at] = !data;
            data_starts[at] = data;
            at += n;
        }
        if starts.first() != Some(&true) {
            return Err(invalid("DEX code must start with an instruction"));
        }
        let destination = |from: usize, off: i32, boundaries: &[bool]| {
            from.checked_add_signed(off as isize)
                .filter(|&i| boundaries.get(i) == Some(&true))
                .ok_or_else(|| invalid("DEX branch or switch target is not a valid boundary"))
        };
        let signed = |p: usize| i32::from(code[p]) | (i32::from(code[p + 1]) << 16);
        let mut array_data = BTreeMap::new();
        let mut switches = BTreeMap::new();
        let mut total_cases = 0usize;
        let mut jumps = vec![None; code.len()];
        for (at, &start) in starts.iter().enumerate() {
            if !start {
                continue;
            }
            let op = code[at] as u8;
            if op == 0x26 {
                let table = destination(at, signed(at + 1), &data_starts)?;
                if code[table] != 0x0300 {
                    return Err(invalid("fill-array-data target is not array data"));
                }
                array_data.insert(at, table);
            }
            if matches!(op, 0x2b | 0x2c) {
                if starts.get(at + 3) != Some(&true) {
                    return Err(invalid("switch has no executable default"));
                }
                let table = destination(at, signed(at + 1), &data_starts)?;
                if code[table] != if op == 0x2b { 0x0100 } else { 0x0200 } {
                    return Err(invalid("incorrect DEX switch table kind"));
                }
                let n = usize::from(code[table + 1]);
                total_cases += n;
                if total_cases > 8192 {
                    return Err(unsupported("managed switch table budget exceeded"));
                }
                let mut cases = Vec::with_capacity(n);
                for j in 0..n {
                    let (key, disp) = if op == 0x2b {
                        (
                            signed(table + 2)
                                .checked_add(j as i32)
                                .ok_or_else(|| invalid("packed-switch keys overflow"))?,
                            signed(table + 4 + j * 2),
                        )
                    } else {
                        (signed(table + 2 + 2 * j), signed(table + 2 + 2 * n + 2 * j))
                    };
                    if cases.last().is_some_and(|&(prev, _)| prev >= key) {
                        return Err(invalid("sparse-switch keys must increase"));
                    }
                    cases.push((key, destination(at, disp, &starts)?));
                }
                switches.insert(at, cases);
            }
            if let Some(off) = offset(code, at) {
                let dest = at
                    .checked_add_signed(off as isize)
                    .filter(|&i| starts.get(i) == Some(&true))
                    .ok_or_else(|| invalid("DEX branch does not target an instruction boundary"))?;
                // Short/conditional zero-offset self branches are explicitly
                // disallowed in those formats. goto/32 is the permitted loop form.
                if off == 0 && code[at] as u8 != 0x2a {
                    return Err(invalid("invalid zero DEX branch displacement"));
                }
                jumps[at] = Some(dest);
            }
        }
        Ok(Self {
            jumps,
            starts,
            switches,
            array_data,
        })
    }
    pub(super) fn validate_tries(&self, body: &armr_package::ManagedBody) -> Result<()> {
        let boundary = |at| self.starts.get(at) == Some(&true);
        for t in &body.tries {
            if !boundary(t.start)
                || (t.end != self.starts.len() && !boundary(t.end))
                || t.handlers.iter().any(|(_, pc)| !boundary(*pc))
            {
                return Err(invalid("DEX try edge not on an instruction boundary"));
            }
        }
        Ok(())
    }
    pub(super) fn is_instruction(&self, at: usize) -> bool {
        self.starts.get(at) == Some(&true)
    }
    pub(super) fn array_data(&self, site: usize) -> Result<usize> {
        self.array_data
            .get(&site)
            .copied()
            .ok_or_else(|| invalid("not a decoded primitive payload"))
    }
    pub(super) fn jump(&self, site: usize) -> Result<usize> {
        self.jumps[site].ok_or_else(|| invalid("not a decoded branch"))
    }
}
// DEX equality compares object identity or null; order remains integer-only.
// Do not invent identity for values currently represented only by their contents.
fn branch_compare(op: u8, left: Value, right: Value) -> Result<bool> {
    if let (Value::Int(a), Value::Int(b)) = (left, right) {
        return Ok(compare(op, a, b));
    }
    let null = |v| matches!(v, Value::Int(0) | Value::NullBundle);
    let reference = |v| {
        !matches!(
            v,
            Value::Int(_) | Value::Long(_) | Value::WideHigh | Value::Unset
        )
    };
    let equal = if op > 1 {
        return Err(invalid("ordered comparison of references"));
    } else if null(left) && (null(right) || reference(right)) {
        null(right)
    } else if null(right) && reference(left) {
        false
    } else if matches!(
        (left, right),
        (Value::View(_), Value::View(_))
            | (Value::PrimitiveArray(_), Value::PrimitiveArray(_))
            | (Value::Activity, Value::Activity)
    ) {
        left == right
    } else {
        return Err(unsupported(
            "reference identities not modeled for these objects",
        ));
    };
    Ok(if op == 0 { equal } else { !equal })
}
fn get(v: &[Value], i: u16) -> Result<i32> {
    match v.get(usize::from(i)) {
        Some(Value::Int(n)) => Ok(*n),
        _ => Err(invalid(
            "managed integer register not initialized or incorrectly typed",
        )),
    }
}
fn put(v: &mut [Value], i: u16, n: i32) -> Result<()> {
    *v.get_mut(usize::from(i))
        .ok_or_else(|| invalid("invalid managed integer destination"))? = Value::Int(n);
    Ok(())
}
pub(super) fn get_long(regs: &[Value], i: u16) -> Result<i64> {
    let at = usize::from(i);
    if let Some([Value::Long(v), Value::WideHigh]) = regs.get(at..at + 2) {
        Ok(*v)
    } else {
        Err(invalid("uninitialized or split wide register pair"))
    }
}
pub(super) fn put_long(regs: &mut [Value], i: u16, n: i64) -> Result<()> {
    let at = usize::from(i);
    let pair = regs
        .get_mut(at..at + 2)
        .ok_or_else(|| invalid("wide destination crosses register frame"))?;
    pair.copy_from_slice(&[Value::Long(n), Value::WideHigh]);
    Ok(())
}
fn long_arithmetic(op: u8, a: i64, b: i64) -> i64 {
    match op {
        0 => a.wrapping_add(b),
        1 => a.wrapping_sub(b),
        2 => a.wrapping_mul(b),
        _ => unreachable!(),
    }
}
fn arithmetic(op: u8, a: i32, b: i32) -> Result<i32> {
    Ok(match op {
        0 => a.wrapping_add(b),
        1 => a.wrapping_sub(b),
        2 => a.wrapping_mul(b),
        5 => a & b,
        6 => a | b,
        7 => a ^ b,
        _ => return Err(unsupported("unsupported integer operation")),
    })
}
fn compare(cond: u8, a: i32, b: i32) -> bool {
    match cond {
        0 => a == b,
        1 => a != b,
        2 => a < b,
        3 => a >= b,
        4 => a > b,
        5 => a <= b,
        _ => unreachable!(),
    }
}
pub(super) fn step(
    regs: &mut [Value],
    code: &[u16],
    at: usize,
    pos: &mut usize,
    layout: &Layout,
) -> Result<bool> {
    let w = code[at];
    let op = w as u8;
    let dst = w >> 8;
    let a = dst & 15;
    let b = dst >> 4;
    match op {
        0x04 => {
            let n = get_long(regs, b)?;
            put_long(regs, a, n)?;
        }
        0x16..=0x19 => {
            let n = match op {
                0x16 => i64::from(code[*pos] as i16),
                0x17 => i64::from(i32::from(code[*pos]) | (i32::from(code[*pos + 1]) << 16)),
                0x18 => (0..4).fold(0i64, |acc, k| acc | (i64::from(code[*pos + k]) << (k * 16))),
                0x19 => i64::from(code[*pos]) << 48,
                _ => unreachable!(),
            };
            *pos += armr_package::managed_instruction_width(w)? - 1;
            put_long(regs, dst, n)?;
        }
        0x31 => {
            let src = code[*pos];
            *pos += 1;
            let left = get_long(regs, src & 255)?;
            let right = get_long(regs, src >> 8)?;
            put(
                regs,
                dst,
                match left.cmp(&right) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                },
            )?;
        }
        0x8d..=0x8f => {
            let v = get(regs, b)?;
            put(
                regs,
                a,
                match op {
                    0x8d => i32::from(v as i8),
                    0x8e => i32::from(v as u16),
                    _ => i32::from(v as i16),
                },
            )?;
        }
        0x81 => {
            let n = get(regs, b)?;
            put_long(regs, a, i64::from(n))?;
        }
        0x84 => {
            let n = get_long(regs, b)?;
            put(regs, a, n as i32)?;
        }
        0x9b..=0x9d => {
            let src = code[*pos];
            *pos += 1;
            let n = long_arithmetic(
                op - 0x9b,
                get_long(regs, src & 255)?,
                get_long(regs, src >> 8)?,
            );
            put_long(regs, dst, n)?;
        }
        0xbb..=0xbd => {
            let n = long_arithmetic(op - 0xbb, get_long(regs, a)?, get_long(regs, b)?);
            put_long(regs, a, n)?;
        }
        0x12 => put(regs, a, i32::from((w as i16) >> 12))?,
        0x13 => {
            put(regs, dst, i32::from(code[*pos] as i16))?;
            *pos += 1;
        }
        0x15 => {
            put(regs, dst, i32::from(code[*pos]) << 16)?;
            *pos += 1;
        }
        0x14 => {
            put(
                regs,
                dst,
                i32::from(code[*pos]) | (i32::from(code[*pos + 1]) << 16),
            )?;
            *pos += 2;
        }
        0x01 => {
            let n = get(regs, b)?;
            put(regs, a, n)?;
        }
        0x28..=0x2a => *pos = layout.jump(at)?,
        0x2b | 0x2c => {
            let key = get(regs, dst)?;
            let cases = layout
                .switches
                .get(&at)
                .ok_or_else(|| invalid("missing switch table"))?;
            *pos = match cases.binary_search_by_key(&key, |&(k, _)| k) {
                Ok(i) => cases[i].1,
                Err(_) => at + 3,
            };
        }
        0x32..=0x37 => {
            if branch_compare(
                op - 0x32,
                *regs
                    .get(a as usize)
                    .ok_or_else(|| invalid("invalid branch register"))?,
                *regs
                    .get(b as usize)
                    .ok_or_else(|| invalid("invalid branch register"))?,
            )? {
                *pos = layout.jump(at)?;
            } else {
                *pos += 1;
            }
        }
        0x38..=0x3d => {
            if branch_compare(
                op - 0x38,
                *regs
                    .get(dst as usize)
                    .ok_or_else(|| invalid("invalid branch register"))?,
                Value::Int(0),
            )? {
                *pos = layout.jump(at)?;
            } else {
                *pos += 1;
            }
        }
        0x90..=0x92 | 0x95..=0x97 => {
            let ab = code[*pos];
            *pos += 1;
            let n = arithmetic(op - 0x90, get(regs, ab & 255)?, get(regs, ab >> 8)?)?;
            put(regs, dst, n)?;
        }
        0xb0..=0xb2 | 0xb5..=0xb7 => {
            let n = arithmetic(op - 0xb0, get(regs, a)?, get(regs, b)?)?;
            put(regs, a, n)?;
        }
        0xd8..=0xda | 0xdd..=0xdf => {
            let ab = code[*pos];
            *pos += 1;
            let input = get(regs, ab & 255)?;
            let literal = i32::from((ab >> 8) as i8);
            let n = if op == 0xd9 {
                literal.wrapping_sub(input)
            } else {
                arithmetic(op - 0xd8, input, literal)?
            };
            put(regs, dst, n)?;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_are_data_not_executable_targets() {
        // At 0, switch v0; at 3, default return. Table at 4 selects the default
        // for INT_MIN, and the switch itself for INT_MIN+1 (bounded guest loop).
        let code = [0x002b, 4, 0, 0x000e, 0x0100, 2, 0, 0x8000, 3, 0, 0, 0];
        let layout = Layout::new(&code).unwrap();
        assert_eq!(layout.switches[&0], [(i32::MIN, 3), (i32::MIN + 1, 0)]);
        assert!(!layout.is_instruction(4));
        let mut middle = code;
        middle[8] = 1;
        assert!(Layout::new(&middle).is_err());
        let mut mismatch = code;
        mismatch[0] = 0x002c;
        assert!(Layout::new(&mismatch).is_err());
        let mut overflow = code;
        overflow[6] = 0xffff;
        overflow[7] = 0x7fff;
        assert!(Layout::new(&overflow).is_err());
        let mut interior = code;
        interior[1] = 6;
        assert!(Layout::new(&interior).is_err());
        assert!(Layout::new(&code[..code.len() - 1]).is_err());
        assert!(Layout::new(&[0x0228, 0x000e, 0x0200, 0]).is_err());
        assert!(Layout::new(&[0x000e, 0x0200, 0]).is_err());
        let sparse = [
            0x002c, 4, 0, 0x000e, 0x0200, 2, 0xffff, 0xffff, 0, 0, 3, 0, 3, 0,
        ];
        assert!(Layout::new(&sparse).is_ok());
        let mut duplicate = sparse;
        duplicate[8] = 0xffff;
        duplicate[9] = 0xffff;
        assert!(Layout::new(&duplicate).is_err());
    }

    #[test]
    fn wide_pairs_overlap_and_wrap_without_scalar_reinterpretation() {
        let mut r = [Value::Unset; 5];
        put_long(&mut r, 0, i64::MIN + 17).unwrap();
        let read = get_long(&r, 0).unwrap();
        put_long(&mut r, 1, read).unwrap(); // overlapping move must read both source words first
        assert!(get_long(&r, 0).is_err());
        assert_eq!(get_long(&r, 1).unwrap(), i64::MIN + 17);
        assert!(get(&r, 2).is_err());
        put(&mut r, 2, 123).unwrap();
        assert!(get_long(&r, 1).is_err());
        put_long(&mut r, 3, i64::MAX).unwrap();
        assert!(put_long(&mut r, 4, 0).is_err());
        assert_eq!(get_long(&r, 3).unwrap(), i64::MAX);
        assert_eq!(long_arithmetic(0, i64::MAX, 1), i64::MIN);
        assert_eq!(long_arithmetic(2, 1i64 << 62, 4), 0);
        assert!(Layout::new(&[0x0018, 1, 2]).is_err());
    }

    #[test]
    fn array_payloads_are_data_even_when_their_bytes_resemble_instructions() {
        let code = [0x0026, 4, 0, 0x000e, 0x0300, 1, 3, 0, 0x0071, 0x000e];
        let l = Layout::new(&code).unwrap();
        assert_eq!(l.array_data(0).unwrap(), 4);
        assert!(!l.is_instruction(4));
        assert!(!l.is_instruction(8));
        let mut wrong = code;
        wrong[1] = 8;
        assert!(Layout::new(&wrong).is_err());
        let mut truncated = code;
        truncated[6] = 7;
        assert!(Layout::new(&truncated).is_err());
        let mut unsupported = code;
        unsupported[5] = 3;
        assert!(Layout::new(&unsupported).is_err());
    }
    #[test]
    fn offsets_are_relative_to_instruction_and_ints_wrap() {
        // goto forward over a two-code-unit const, then backward to its start.
        let g = Layout::new(&[0x0328, 0x0013, 123, 0xfe28]).unwrap();
        assert_eq!(g.jump(0).unwrap(), 3);
        assert_eq!(g.jump(3).unwrap(), 1);
        assert!(Layout::new(&[0x0228, 0x0013, 123, 0x000e]).is_err());
        assert_eq!(arithmetic(0, i32::MAX, 1).unwrap(), i32::MIN);
        assert_eq!(arithmetic(1, i32::MIN, 1).unwrap(), i32::MAX);
        assert_eq!(arithmetic(2, i32::MAX, 2).unwrap(), -2);
    }
}

#[cfg(test)]
mod invoke_range_tests {
    use super::*;

    #[test]
    fn invoke_range_decodes_count_registers_and_rejects_bad_ranges() {
        for (op, canonical) in [(0x74, 0x6e), (0x75, 0x6f), (0x76, 0x70), (0x77, 0x71)] {
            assert_eq!(invoke_kind(op), Some(canonical));
        }
        assert_eq!(invoke_kind(0x78), None);

        let (call_op, count, slots) = invoke_registers(0x74, 0x0374, 0x0010, 5).unwrap();
        assert_eq!(call_op, 0x6e);
        assert_eq!(count, 3);
        assert_eq!(slots, [16usize, 17, 18, 0, 0]);

        let (call_op, count, slots) = invoke_registers(0x77, 0x0077, 0, 0).unwrap();
        assert_eq!(call_op, 0x71);
        assert_eq!(count, 0);
        assert_eq!(slots, [0usize; 5]);

        assert!(invoke_registers(0x77, 0x0677, 0, 5).is_err());
        assert!(invoke_registers(0x77, 0x0277, 0, 1).is_err());
        assert!(invoke_registers(0x74, 0x0274, 0xffff, 5).is_err());
        assert!(invoke_registers(0x74, 0x0274, 0xfffe, 5).is_ok());

        let (call_op, count, slots) = invoke_registers(0x71, 0x1071, 0x0002, 1).unwrap();
        assert_eq!(call_op, 0x71);
        assert_eq!(count, 1);
        assert_eq!(slots, [2usize, 0, 0, 0, 0]);
    }

    #[test]
    fn invoke_arguments_checks_frame_for_high_registers_and_zero_count() {
        let slots = [16usize, 17, 0, 0, 0];
        let frame = [Value::Int(0); 18];
        assert!(invoke_arguments(&frame, &slots, 2).is_ok());
        let short = [Value::Int(0); 17];
        assert!(invoke_arguments(&short, &slots, 2).is_err());
        assert!(invoke_arguments(&[], &[0usize; 5], 0).is_ok());
    }
}
