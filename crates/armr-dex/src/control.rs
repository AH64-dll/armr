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
        0x6e..=0x72 => Some(op),
        0x74..=0x78 => Some(op - 6),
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
    if (0x74..=0x78).contains(&op) {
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
    let null = |v| matches!(v, Value::Int(0) | Value::NullBundle | Value::ObjectNull);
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
    } else if (null(right) && reference(left))
        || matches!(
            (left, right),
            (
                Value::ObjectArray(_),
                Value::Object(_) | Value::PrimitiveArray(_)
            ) | (
                Value::Object(_) | Value::PrimitiveArray(_),
                Value::ObjectArray(_)
            )
        )
    {
        false // separate identity domains, even when numeric IDs coincide
    } else if (matches!(left, Value::Class(_) | Value::Intent(_)) && reference(right))
        || (matches!(right, Value::Class(_) | Value::Intent(_)) && reference(left))
    {
        // Class and delivered Intent identities have separate exact domains.
        left == right
    } else if matches!(
        (left, right),
        (Value::View(_), Value::View(_))
            | (Value::PrimitiveArray(_), Value::PrimitiveArray(_))
            | (Value::ObjectArray(_), Value::ObjectArray(_))
            | (Value::Object(_), Value::Object(_))
            | (Value::Activity, Value::Activity)
            | (Value::Application, Value::Application)
            | (Value::Activity, Value::Application)
            | (Value::Application, Value::Activity)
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
fn check_division_int_destination(regs: &[Value], dst: u16) -> Result<()> {
    regs.get(usize::from(dst))
        .ok_or_else(|| invalid("invalid division destination"))?;
    Ok(())
}
fn check_division_long_destination(regs: &[Value], dst: u16) -> Result<()> {
    let at = usize::from(dst);
    let end = at
        .checked_add(2)
        .ok_or_else(|| invalid("wide division destination crosses register frame"))?;
    regs.get(at..end)
        .ok_or_else(|| invalid("wide division destination crosses register frame"))?;
    Ok(())
}
pub(super) fn division_step(
    regs: &mut [Value],
    code: &[u16],
    at: usize,
    pos: &mut usize,
) -> Result<Option<bool>> {
    let w = *code
        .get(at)
        .ok_or_else(|| invalid("missing division instruction"))?;
    let op = (w & 0xff) as u8;
    match op {
        0x93 | 0x94 | 0x9e | 0x9f => {
            let src = *code
                .get(*pos)
                .ok_or_else(|| invalid("truncated division instruction"))?;
            *pos += 1;
            let dst = w >> 8;
            if matches!(op, 0x93 | 0x94) {
                let left = get(regs, src & 255)?;
                let right = get(regs, src >> 8)?;
                check_division_int_destination(regs, dst)?;
                if right == 0 {
                    return Ok(Some(false));
                }
                let value = if op == 0x93 {
                    left.wrapping_div(right)
                } else {
                    left.wrapping_rem(right)
                };
                put(regs, dst, value)?;
            } else {
                let left = get_long(regs, src & 255)?;
                let right = get_long(regs, src >> 8)?;
                check_division_long_destination(regs, dst)?;
                if right == 0 {
                    return Ok(Some(false));
                }
                let value = if op == 0x9e {
                    left.wrapping_div(right)
                } else {
                    left.wrapping_rem(right)
                };
                put_long(regs, dst, value)?;
            }
            Ok(Some(true))
        }
        0xb3 | 0xb4 | 0xbe | 0xbf => {
            let a = (w >> 8) & 0xf;
            let b = (w >> 12) & 0xf;
            if matches!(op, 0xb3 | 0xb4) {
                let left = get(regs, a)?;
                let right = get(regs, b)?;
                check_division_int_destination(regs, a)?;
                if right == 0 {
                    return Ok(Some(false));
                }
                let value = if op == 0xb3 {
                    left.wrapping_div(right)
                } else {
                    left.wrapping_rem(right)
                };
                put(regs, a, value)?;
            } else {
                let left = get_long(regs, a)?;
                let right = get_long(regs, b)?;
                check_division_long_destination(regs, a)?;
                if right == 0 {
                    return Ok(Some(false));
                }
                let value = if op == 0xbe {
                    left.wrapping_div(right)
                } else {
                    left.wrapping_rem(right)
                };
                put_long(regs, a, value)?;
            }
            Ok(Some(true))
        }
        0xd3 | 0xd4 | 0xdb | 0xdc => {
            let operand = *code
                .get(*pos)
                .ok_or_else(|| invalid("truncated division instruction"))?;
            *pos += 1;
            let (dst, src, literal) = match op {
                0xd3 | 0xd4 => ((w >> 8) & 0xf, (w >> 12) & 0xf, i32::from(operand as i16)),
                _ => (w >> 8, operand & 255, i32::from((operand >> 8) as i8)),
            };
            let left = get(regs, src)?;
            check_division_int_destination(regs, dst)?;
            if literal == 0 {
                return Ok(Some(false));
            }
            let value = if matches!(op, 0xd3 | 0xdb) {
                left.wrapping_div(literal)
            } else {
                left.wrapping_rem(literal)
            };
            put(regs, dst, value)?;
            Ok(Some(true))
        }
        _ => Ok(None),
    }
}
fn object_value(value: Value) -> bool {
    matches!(
        value,
        Value::Int(0)
            | Value::Exception(_)
            | Value::Inflater
            | Value::OwnPackage
            | Value::PackageManager
            | Value::PackageInfo
            | Value::ApplicationInfo
            | Value::OwnVersionName
            | Value::Activity
            | Value::Application
            | Value::Intent(_)
            | Value::NullBundle
            | Value::View(_)
            | Value::PrimitiveArray(_)
            | Value::ObjectArray(_)
            | Value::Object(_)
            | Value::ObjectNull
            | Value::Resources
            | Value::ResourceText(_)
            | Value::Str(_)
            | Value::Class(_)
    )
}
pub(super) fn move_registers(op: u8, w: u16, extra: &[u16]) -> Result<(u16, u16)> {
    match op {
        0x01 | 0x04 | 0x07 => Ok(((w >> 8) & 15, w >> 12)),
        0x02 | 0x05 | 0x08 => Ok((
            w >> 8,
            *extra
                .first()
                .ok_or_else(|| invalid("truncated DEX instruction"))?,
        )),
        0x03 | 0x06 | 0x09 => {
            if w != u16::from(op) {
                return Err(invalid("DEX 32x move has a nonzero reserved high byte"));
            }
            let dst = *extra
                .first()
                .ok_or_else(|| invalid("truncated DEX instruction"))?;
            let src = *extra
                .get(1)
                .ok_or_else(|| invalid("truncated DEX instruction"))?;
            Ok((dst, src))
        }
        _ => Err(invalid("not a managed DEX move opcode")),
    }
}
fn move_scalar(regs: &mut [Value], dst: u16, src: u16) -> Result<()> {
    let n = get(regs, src)?;
    put(regs, dst, n)
}
fn move_wide(regs: &mut [Value], dst: u16, src: u16) -> Result<()> {
    let n = get_long(regs, src)?;
    put_long(regs, dst, n)
}
fn move_object(regs: &mut [Value], dst: u16, src: u16) -> Result<()> {
    let value = *regs
        .get(usize::from(src))
        .ok_or_else(|| invalid("invalid move source register"))?;
    if !object_value(value) {
        return Err(invalid("uninitialized move source"));
    }
    *regs
        .get_mut(usize::from(dst))
        .ok_or_else(|| invalid("invalid move destination register"))? = value;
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
fn long_bitwise(op: u8, a: i64, b: i64) -> i64 {
    match op {
        0 => a & b,
        1 => a | b,
        2 => a ^ b,
        _ => unreachable!(),
    }
}
fn long_shift(op: u8, a: i64, b: i32) -> Result<i64> {
    let count = (b & 63) as u32;
    Ok(match op {
        0 => a.wrapping_shl(count),
        1 => a.wrapping_shr(count),
        2 => ((a as u64) >> count) as i64,
        _ => return Err(unsupported("unsupported long shift")),
    })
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
fn shift(op: u8, a: i32, b: i32) -> Result<i32> {
    let count = (b & 31) as u32;
    Ok(match op {
        0 => a.wrapping_shl(count),
        1 => a.wrapping_shr(count),
        2 => ((a as u32) >> count) as i32,
        _ => return Err(unsupported("unsupported integer shift")),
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
        0x01..=0x09 => {
            let extra = code
                .get(*pos..)
                .ok_or_else(|| invalid("truncated DEX instruction"))?;
            let (dst, src) = move_registers(op, w, extra)?;
            match op {
                0x01..=0x03 => move_scalar(regs, dst, src)?,
                0x04..=0x06 => move_wide(regs, dst, src)?,
                0x07..=0x09 => move_object(regs, dst, src)?,
                _ => unreachable!(),
            }
            *pos += armr_package::managed_instruction_width(w)? - 1;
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
        0x7b | 0x7c => {
            let n = get(regs, b)?;
            put(regs, a, if op == 0x7b { n.wrapping_neg() } else { !n })?;
        }
        0x7d | 0x7e => {
            let n = get_long(regs, b)?;
            put_long(regs, a, if op == 0x7d { n.wrapping_neg() } else { !n })?;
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
        0xa0..=0xa5 => {
            let src = code[*pos];
            *pos += 1;
            let left = get_long(regs, src & 255)?;
            let n = if op <= 0xa2 {
                long_bitwise(op - 0xa0, left, get_long(regs, src >> 8)?)
            } else {
                long_shift(op - 0xa3, left, get(regs, src >> 8)?)?
            };
            put_long(regs, dst, n)?;
        }
        0xbb..=0xbd => {
            let n = long_arithmetic(op - 0xbb, get_long(regs, a)?, get_long(regs, b)?);
            put_long(regs, a, n)?;
        }
        0xc0..=0xc5 => {
            let left = get_long(regs, a)?;
            let n = if op <= 0xc2 {
                long_bitwise(op - 0xc0, left, get_long(regs, b)?)
            } else {
                long_shift(op - 0xc3, left, get(regs, b)?)?
            };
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
        0x98..=0x9a => {
            let bbcc = code[*pos];
            *pos += 1;
            let n = shift(op - 0x98, get(regs, bbcc & 255)?, get(regs, bbcc >> 8)?)?;
            put(regs, dst, n)?;
        }
        0xb0..=0xb2 | 0xb5..=0xb7 => {
            let n = arithmetic(op - 0xb0, get(regs, a)?, get(regs, b)?)?;
            put(regs, a, n)?;
        }
        0xb8..=0xba => {
            let n = shift(op - 0xb8, get(regs, a)?, get(regs, b)?)?;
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
        0xd0..=0xd2 | 0xd5..=0xd7 => {
            let input = get(regs, b)?;
            let literal = i32::from(code[*pos] as i16);
            *pos += 1;
            let n = if op == 0xd1 {
                literal.wrapping_sub(input)
            } else {
                arithmetic(op - 0xd0, input, literal)?
            };
            put(regs, a, n)?;
        }
        0xe0..=0xe2 => {
            let ab = code[*pos];
            *pos += 1;
            let input = get(regs, ab & 255)?;
            let literal = i32::from((ab >> 8) as i8);
            let n = shift(op - 0xe0, input, literal)?;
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
    fn ordinary_handle_moves_copy_identity_and_compare_null_without_alias_collapse() {
        let mut regs = [Value::Object(7), Value::Unset, Value::Object(8)];
        move_object(&mut regs, 1, 0).unwrap();
        assert!(regs[0] == Value::Object(7) && regs[1] == Value::Object(7));
        assert!(branch_compare(0, regs[0], regs[1]).unwrap());
        assert!(branch_compare(1, regs[0], regs[2]).unwrap());
        assert!(branch_compare(0, Value::ObjectNull, Value::Int(0)).unwrap());
        assert!(branch_compare(1, regs[0], Value::ObjectNull).unwrap());
        assert!(!branch_compare(0, Value::ObjectArray(7), Value::Object(7)).unwrap());
        assert!(!branch_compare(0, Value::ObjectArray(7), Value::PrimitiveArray(7)).unwrap());
        assert!(branch_compare(0, Value::ObjectArray(7), Value::ObjectArray(7)).unwrap());
        assert!(branch_compare(1, Value::ObjectArray(7), Value::ObjectArray(8)).unwrap());
    }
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
    fn high_register_move_decoding_covers_22x_and_32x() {
        assert_eq!(move_registers(0x01, 0x3201, &[]).unwrap(), (2, 3));
        for op in [0x02u8, 0x05, 0x08] {
            let w = 0xaa00 | u16::from(op);
            assert_eq!(move_registers(op, w, &[0x1234]).unwrap(), (0xaa, 0x1234));
            assert!(move_registers(op, w, &[]).is_err());
        }
        for op in [0x03u8, 0x06, 0x09] {
            assert_eq!(
                move_registers(op, u16::from(op), &[0x1234, 0x5678]).unwrap(),
                (0x1234, 0x5678)
            );
            assert!(move_registers(op, u16::from(op) | 0x0100, &[0x1234, 0x5678]).is_err());
            assert!(move_registers(op, u16::from(op), &[0x1234]).is_err());
        }
        assert!(move_registers(0x00, 0, &[]).is_err());
    }

    #[test]
    fn high_register_moves_preserve_categories_and_frame_bounds() {
        let mut r = [Value::Unset; 24];
        put(&mut r, 18, 7).unwrap();
        move_scalar(&mut r, 16, 18).unwrap();
        assert!(r[16] == Value::Int(7));
        assert!(move_scalar(&mut r, 24, 16).is_err());
        assert!(move_scalar(&mut r, 16, 24).is_err());

        r[18] = Value::Int(0);
        move_object(&mut r, 16, 18).unwrap();
        assert!(r[16] == Value::Int(0));
        assert!(move_object(&mut r, 24, 16).is_err());
        r[17] = Value::NullBundle;
        move_object(&mut r, 19, 17).unwrap();
        assert!(r[19] == Value::NullBundle);
        r[17] = Value::Int(1);
        assert!(move_object(&mut r, 20, 17).is_err());
        assert!(r[20] == Value::Unset);
        r[17] = Value::Long(9);
        assert!(move_object(&mut r, 20, 17).is_err());
        assert!(move_scalar(&mut r, 20, 17).is_err());
        assert!(move_scalar(&mut r, 20, 19).is_err());

        put_long(&mut r, 18, i64::MIN + 3).unwrap();
        move_wide(&mut r, 16, 18).unwrap();
        assert_eq!(get_long(&r, 16).unwrap(), i64::MIN + 3);

        put_long(&mut r, 20, i64::MAX - 2).unwrap();
        move_wide(&mut r, 21, 20).unwrap();
        assert_eq!(get_long(&r, 21).unwrap(), i64::MAX - 2);
        assert!(get_long(&r, 20).is_err());

        assert!(move_wide(&mut r, 23, 16).is_err());
        assert!(move_wide(&mut r, 16, 23).is_err());
    }

    #[test]
    fn step_executes_high_register_moves() {
        let mut regs = [Value::Unset; 24];
        put(&mut regs, 18, 7).unwrap();
        let code = [0x1002u16, 0x0012];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 2);
        assert!(regs[16] == Value::Int(7));

        let mut wide = [Value::Unset; 24];
        put_long(&mut wide, 18, 123_456_789).unwrap();
        let code = [0x0006u16, 0x0010, 0x0012];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut wide, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 3);
        assert_eq!(get_long(&wide, 16).unwrap(), 123_456_789);

        let mut objects = [Value::Unset; 24];
        objects[18] = Value::NullBundle;
        let code = [0x1008u16, 0x0012];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut objects, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 2);
        assert!(objects[16] == Value::NullBundle);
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

    #[test]
    fn integer_shifts_mask_counts_and_distinguish_signedness() {
        assert_eq!(shift(0, 1, 31).unwrap(), i32::MIN);
        assert_eq!(shift(0, i32::MIN, 1).unwrap(), 0);
        assert_eq!(shift(1, -8, 1).unwrap(), -4);
        assert_eq!(shift(1, -8, 33).unwrap(), -4);
        assert_eq!(shift(1, -1, -1).unwrap(), -1);
        assert_eq!(shift(2, -1, 1).unwrap(), i32::MAX);
        assert_eq!(shift(2, -1, 31).unwrap(), 1);
        assert_eq!(shift(2, -1, 32).unwrap(), -1);
        assert_eq!(shift(2, i32::MIN, 31).unwrap(), 1);
        assert!(shift(3, 1, 1).is_err());
    }

    #[test]
    fn lit16_integer_arithmetic_uses_22s_registers_and_sign_extension() {
        let mut regs = [Value::Unset; 4];
        put(&mut regs, 1, 7).unwrap();

        // add-int/lit16 v0, v1, #-1
        let code = [0x10d0u16, 0xffff];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 2);
        assert_eq!(get(&regs, 0).unwrap(), 6);

        // rsub-int v0, v1, #2 computes 2 - 7, not 7 - 2.
        let code = [0x10d1u16, 2];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 2);
        assert_eq!(get(&regs, 0).unwrap(), -5);

        // mul-int/lit16 v0, v1, #-3
        let code = [0x10d2u16, 0xfffd];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 2);
        assert_eq!(get(&regs, 0).unwrap(), -21);

        put(&mut regs, 1, 0x0f0f).unwrap();
        for (op, literal, expected) in [
            (0xd5u16, 0x00ffu16, 0x000fi32),
            (0xd6u16, 0x1000u16, 0x1f0fi32),
            (0xd7u16, 0x00ffu16, 0x0ff0i32),
        ] {
            let code = [0x10d0u16 | op, literal];
            let layout = Layout::new(&code).unwrap();
            let mut pos = 1;
            assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
            assert_eq!(pos, 2);
            assert_eq!(get(&regs, 0).unwrap(), expected);
        }
    }

    #[test]
    fn lit16_integer_arithmetic_handles_division_and_rejects_malformed_forms() {
        assert!(Layout::new(&[0x00d0u16]).is_err());

        let mut regs = [Value::Unset; 4];
        put(&mut regs, 1, 7).unwrap();
        let code = [0x1fd0u16, 1]; // A=15 destination, B=1 source.
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());
        assert_eq!(get(&regs, 1).unwrap(), 7);

        let mut bad = [Value::Unset; 4];
        let code = [0x10d0u16, 1];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut bad, &code, 0, &mut pos, &layout).is_err());

        let mut regs = [Value::Unset; 4];
        put(&mut regs, 1, 7).unwrap();
        put(&mut regs, 2, -3).unwrap();

        // 23x div-int/rem-int v0, v1, v2.
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x0093u16, 0x0201], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(pos, 2);
        assert_eq!(get(&regs, 0).unwrap(), -2);
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x0094u16, 0x0201], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get(&regs, 0).unwrap(), 1);

        // 12x div-int/rem-int/2addr v0, v2.
        put(&mut regs, 0, 7).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x20b3u16], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(pos, 1);
        assert_eq!(get(&regs, 0).unwrap(), -2);
        put(&mut regs, 0, 7).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x20b4u16], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get(&regs, 0).unwrap(), 1);

        // 22s div-int/rem-int/lit16 v0, v1, #-3.
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x10d3u16, 0xfffd], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get(&regs, 0).unwrap(), -2);
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x10d4u16, 0xfffd], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get(&regs, 0).unwrap(), 1);

        // 22b div-int/rem-int/lit8 v0, v1, #-3.
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x00dbu16, 0xfd01], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get(&regs, 0).unwrap(), -2);
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x00dcu16, 0xfd01], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get(&regs, 0).unwrap(), 1);

        // Java MIN/-1 wraps and has zero remainder.
        put(&mut regs, 1, i32::MIN).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x10d3u16, 0xffff], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get(&regs, 0).unwrap(), i32::MIN);
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x10d4u16, 0xffff], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get(&regs, 0).unwrap(), 0);

        // Divide by zero completes without modifying the destination.
        put(&mut regs, 0, 42).unwrap();
        put(&mut regs, 1, 7).unwrap();
        put(&mut regs, 2, 0).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x10d3u16, 0], 0, &mut pos).unwrap(),
            Some(false)
        );
        assert_eq!(get(&regs, 0).unwrap(), 42);
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x0093u16, 0x0201], 0, &mut pos).unwrap(),
            Some(false)
        );
        assert_eq!(get(&regs, 0).unwrap(), 42);

        // Destination bounds and operand types are validated before Java
        // divide-by-zero behavior or success is reported.
        let mut pos = 1;
        assert!(division_step(&mut regs, &[0x1fd3u16, 0], 0, &mut pos).is_err());
        let mut pos = 1;
        assert!(division_step(&mut regs, &[0x10d3u16], 0, &mut pos).is_err());
        let mut pos = 1;
        assert!(division_step(&mut regs, &[0x0093u16, 0x0301], 0, &mut pos).is_err());
        let mut pos = 1;
        assert_eq!(
            division_step(&mut regs, &[0x10d0u16, 1], 0, &mut pos).unwrap(),
            None
        );
    }

    #[test]
    fn integer_shift_forms_execute_and_validate_registers() {
        let mut regs = [Value::Int(0); 4];
        put(&mut regs, 1, 3).unwrap();
        put(&mut regs, 0, 33).unwrap();
        let code = [0x0298u16, 0x0001];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 2);
        assert_eq!(get(&regs, 2).unwrap(), 6);

        let mut regs = [Value::Int(0); 4];
        put(&mut regs, 1, -1).unwrap();
        put(&mut regs, 2, 1).unwrap();
        let code = [0x21bau16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(get(&regs, 1).unwrap(), i32::MAX);

        let mut regs = [Value::Int(0); 4];
        put(&mut regs, 3, i32::MIN).unwrap();
        let code = [0x03e1u16, 0xff03];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 2);
        assert_eq!(get(&regs, 3).unwrap(), -1);

        let mut regs = [Value::Int(1)];
        let code = [0x0098u16, 0x0001];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());
    }

    #[test]
    fn rsub_int_lit8_reverses_subtraction() {
        let mut regs = [Value::Unset; 2];
        put(&mut regs, 1, 7).unwrap();
        // rsub-int/lit8 v0, v1, #+2 computes #+2 - v1 = -5, not v1 - #+2 = 5.
        let code = [0x00d9u16, 0x0201];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 2);
        assert_eq!(get(&regs, 0).unwrap(), -5);
        assert_ne!(get(&regs, 0).unwrap(), 5);
    }

    #[test]
    fn unary_int_and_long_operations_wrap_and_preserve_pairs() {
        let mut regs = [Value::Unset; 4];
        put(&mut regs, 1, i32::MIN).unwrap();
        let code = [0x107bu16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(pos, 1);
        assert_eq!(get(&regs, 0).unwrap(), i32::MIN);

        put(&mut regs, 1, 0).unwrap();
        let code = [0x107cu16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(get(&regs, 0).unwrap(), -1);

        let mut longs = [Value::Unset; 4];
        put_long(&mut longs, 0, i64::MIN).unwrap();
        let code = [0x017du16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut longs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(get_long(&longs, 1).unwrap(), i64::MIN);
        assert!(get_long(&longs, 0).is_err());

        put_long(&mut longs, 0, 0).unwrap();
        let code = [0x017eu16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut longs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(get_long(&longs, 1).unwrap(), -1);
    }

    #[test]
    fn unary_operations_reject_unset_wrong_type_and_out_of_bounds() {
        let mut regs = [Value::Unset; 4];
        let code = [0x107bu16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());

        put(&mut regs, 1, 0).unwrap();
        let code = [0x1f7bu16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());

        let code = [0xf07bu16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());

        let code = [0x107du16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());

        let mut longs = [Value::Unset; 3];
        put_long(&mut longs, 0, 1).unwrap();
        let code = [0x027du16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut longs, &code, 0, &mut pos, &layout).is_err());
        assert_eq!(get_long(&longs, 0).unwrap(), 1);
    }

    #[test]
    fn long_bitwise_and_shift_forms_execute_for_23x_and_2addr() {
        let mut regs = [Value::Unset; 8];
        put_long(&mut regs, 2, 12).unwrap();
        put_long(&mut regs, 4, 10).unwrap();
        for (op, expected) in [(0xa0u16, 8i64), (0xa1, 14), (0xa2, 6)] {
            let code = [op, 0x0402];
            let layout = Layout::new(&code).unwrap();
            let mut pos = 1;
            assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
            assert_eq!(pos, 2);
            assert_eq!(get_long(&regs, 0).unwrap(), expected);
        }

        put_long(&mut regs, 2, -8).unwrap();
        put(&mut regs, 6, 1).unwrap();
        for (op, expected) in [
            (0xa3u16, -16i64),
            (0xa4, -4),
            (0xa5, 0x7fff_ffff_ffff_fffci64),
        ] {
            let code = [op, 0x0602];
            let layout = Layout::new(&code).unwrap();
            let mut pos = 1;
            assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
            assert_eq!(pos, 2);
            assert_eq!(get_long(&regs, 0).unwrap(), expected);
        }

        // The shift count is a single int register masked to 63, not a long pair.
        put_long(&mut regs, 0, 1).unwrap();
        put_long(&mut regs, 2, 1).unwrap();
        put(&mut regs, 6, 65).unwrap();
        let code = [0xa3u16, 0x0602];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(get_long(&regs, 0).unwrap(), 2);

        // Destination may alias the right long source; both sources must be read first.
        put_long(&mut regs, 2, 12).unwrap();
        put_long(&mut regs, 4, 10).unwrap();
        let code = [0x04a0u16, 0x0402];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
        assert_eq!(get_long(&regs, 4).unwrap(), 8);

        put_long(&mut regs, 2, 10).unwrap();
        for (op, expected) in [(0xc0u16, 8i64), (0xc1, 14), (0xc2, 6)] {
            put_long(&mut regs, 0, 12).unwrap();
            let code = [0x20c0u16 | op];
            let layout = Layout::new(&code).unwrap();
            let mut pos = 1;
            assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
            assert_eq!(pos, 1);
            assert_eq!(get_long(&regs, 0).unwrap(), expected);
        }

        put(&mut regs, 6, 1).unwrap();
        for (op, expected) in [
            (0xc3u16, -16i64),
            (0xc4, -4),
            (0xc5, 0x7fff_ffff_ffff_fffci64),
        ] {
            put_long(&mut regs, 0, -8).unwrap();
            let code = [0x60c0u16 | op];
            let layout = Layout::new(&code).unwrap();
            let mut pos = 1;
            assert!(step(&mut regs, &code, 0, &mut pos, &layout).unwrap());
            assert_eq!(pos, 1);
            assert_eq!(get_long(&regs, 0).unwrap(), expected);
        }
    }

    #[test]
    fn long_bitwise_and_shift_reject_bad_pairs_types_and_division_validates_forms() {
        let mut regs = [Value::Unset; 8];
        let code = [0x00a0u16, 0x0402];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());

        put(&mut regs, 2, 1).unwrap();
        put_long(&mut regs, 4, 1).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());

        put_long(&mut regs, 2, 1).unwrap();
        let code = [0x00a3u16, 0x0602];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());
        put_long(&mut regs, 6, 1).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());

        put_long(&mut regs, 2, 1).unwrap();
        put_long(&mut regs, 4, 1).unwrap();
        let code = [0xfea0u16, 0x0402];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut regs, &code, 0, &mut pos, &layout).is_err());

        let mut bad = [Value::Unset; 8];
        put(&mut bad, 0, 1).unwrap();
        let code = [0x20c0u16];
        let layout = Layout::new(&code).unwrap();
        let mut pos = 1;
        assert!(step(&mut bad, &code, 0, &mut pos, &layout).is_err());

        let mut div = [Value::Unset; 8];
        put_long(&mut div, 2, -7).unwrap();
        put_long(&mut div, 4, 3).unwrap();

        // 23x div-long/rem-long v0, v2, v4.
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x009eu16, 0x0402], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(pos, 2);
        assert_eq!(get_long(&div, 0).unwrap(), -2);
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x009fu16, 0x0402], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get_long(&div, 0).unwrap(), -1);

        // 12x div-long/rem-long/2addr v0, v2.
        put_long(&mut div, 2, 3).unwrap();
        put_long(&mut div, 0, -7).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x20beu16], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(pos, 1);
        assert_eq!(get_long(&div, 0).unwrap(), -2);
        put_long(&mut div, 0, -7).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x20bfu16], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get_long(&div, 0).unwrap(), -1);

        // Destination aliasing reads both wide operands before writing.
        put_long(&mut div, 2, -7).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x029eu16, 0x0402], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get_long(&div, 2).unwrap(), -2);

        // Java MIN/-1 wraps and has zero remainder.
        put_long(&mut div, 2, i64::MIN).unwrap();
        put_long(&mut div, 4, -1).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x009eu16, 0x0402], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get_long(&div, 0).unwrap(), i64::MIN);
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x009fu16, 0x0402], 0, &mut pos).unwrap(),
            Some(true)
        );
        assert_eq!(get_long(&div, 0).unwrap(), 0);

        // Divide by zero completes without modifying the destination.
        put_long(&mut div, 0, 99).unwrap();
        put_long(&mut div, 2, -7).unwrap();
        put_long(&mut div, 4, 0).unwrap();
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x009eu16, 0x0402], 0, &mut pos).unwrap(),
            Some(false)
        );
        assert_eq!(get_long(&div, 0).unwrap(), 99);

        // Wide destination bounds and operand pairs are validated before
        // Java divide-by-zero behavior or success is reported.
        let mut pos = 1;
        assert!(division_step(&mut div, &[0x079eu16, 0x0402], 0, &mut pos).is_err());
        let mut pos = 1;
        assert!(division_step(&mut div, &[0x009eu16], 0, &mut pos).is_err());
        let mut bad_div = [Value::Unset; 8];
        put_long(&mut bad_div, 2, 7).unwrap();
        let mut pos = 1;
        assert!(division_step(&mut bad_div, &[0x009eu16, 0x0402], 0, &mut pos).is_err());
        let mut pos = 1;
        assert_eq!(
            division_step(&mut div, &[0x00a0u16, 0x0402], 0, &mut pos).unwrap(),
            None
        );
    }

    #[test]
    fn application_context_is_object_identity_distinct_from_activity() {
        let mut regs = [Value::Unset; 2];
        regs[1] = Value::Application;
        move_object(&mut regs, 0, 1).unwrap();
        assert!(regs[0] == Value::Application);
        assert!(branch_compare(0, Value::Application, Value::Application).unwrap());
        assert!(!branch_compare(0, Value::Application, Value::Activity).unwrap());
        assert!(!branch_compare(0, Value::Activity, Value::Application).unwrap());
        assert!(branch_compare(1, Value::Application, Value::Activity).unwrap());
        assert!(!branch_compare(0, Value::Application, Value::Int(0)).unwrap());
    }
}

#[cfg(test)]
mod invoke_range_tests {
    use super::*;

    #[test]
    fn invoke_range_decodes_count_registers_and_rejects_bad_ranges() {
        for (op, canonical) in [
            (0x74, 0x6e),
            (0x75, 0x6f),
            (0x76, 0x70),
            (0x77, 0x71),
            (0x78, 0x72),
        ] {
            assert_eq!(invoke_kind(op), Some(canonical));
        }
        assert_eq!(invoke_kind(0x73), None);
        assert_eq!(invoke_kind(0x79), None);
        assert_eq!(
            invoke_registers(0x78, 0x0378, 0x0010, 5).unwrap(),
            (0x72, 3, [16, 17, 18, 0, 0])
        );
        assert!(invoke_registers(0x78, 0x0678, 0, 5).is_err());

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
