//! Per-launch primitive DEX arrays. Each array has a distinct identity and
//! immutable element type. All five modeled integral families share one
//! bounded store, never guest or host memory pointers.
use super::{control::Layout, invalid, unsupported, JavaException, ManagedProgram, Value};
use armr_types::{ArmrError, Result};
const MAX_OBJECTS: usize = 256;
const MAX_ELEMENTS: usize = 256 * 1024;
#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) enum Kind {
    Bool,
    Byte,
    Char,
    Short,
    Int,
}
impl Kind {
    fn width(self) -> usize {
        match self {
            Self::Byte | Self::Bool => 1,
            Self::Char | Self::Short => 2,
            Self::Int => 4,
        }
    }
    fn narrow(self, v: i32) -> Step<i32> {
        Ok(match self {
            Self::Bool => match v {
                0 | 1 => v,
                _ => return Err(Fault::Model(invalid("boolean array requires 0 or 1"))),
            },
            Self::Byte => i32::from(v as i8),
            Self::Short => i32::from(v as i16),
            Self::Char => i32::from(v as u16),
            Self::Int => v,
        })
    }
}
pub(super) fn array_type(p: &ManagedProgram, id: u16) -> Result<Kind> {
    match p.types.get(usize::from(id)).map(String::as_str) {
        Some("[I") => Ok(Kind::Int),
        Some("[Z") => Ok(Kind::Bool),
        Some("[B") => Ok(Kind::Byte),
        Some("[S") => Ok(Kind::Short),
        Some("[C") => Ok(Kind::Char),
        Some(_) => Err(unsupported("unmodeled DEX array component type")),
        None => Err(invalid("invalid DEX array type")),
    }
}
pub(super) enum Fault {
    Java(JavaException),
    Model(ArmrError),
}
impl From<ArmrError> for Fault {
    fn from(e: ArmrError) -> Self {
        Self::Model(e)
    }
}
type Step<T> = std::result::Result<T, Fault>;
struct Array {
    kind: Kind,
    values: Vec<i32>,
}
#[derive(Default)]
pub(super) struct Heap {
    objects: Vec<Array>,
    elements: usize,
}
fn integer(v: Value) -> Step<i32> {
    if let Value::Int(n) = v {
        Ok(n)
    } else {
        Err(invalid("array requires an integer register").into())
    }
}
fn object(v: Value, copy: bool) -> Step<usize> {
    match v {
        Value::PrimitiveArray(id) => Ok(id),
        Value::NullBundle | Value::ObjectNull | Value::Int(0) => {
            Err(Fault::Java(JavaException::NullPointer))
        }
        Value::Unset | Value::Int(_) | Value::WideHigh | Value::Long(_) => {
            Err(invalid("primitive or uninitialized register used as an array reference").into())
        }
        _ if copy => Err(Fault::Java(JavaException::ArrayStore)),
        _ => Err(invalid("array operation requires an actual primitive array").into()),
    }
}
fn slot(pos: i32, n: i32, len: usize) -> Step<std::ops::Range<usize>> {
    let err = || Fault::Java(JavaException::ArrayBounds);
    let start = usize::try_from(pos).map_err(|_| err())?;
    let count = usize::try_from(n).map_err(|_| err())?;
    let end = start.checked_add(count).ok_or_else(err)?;
    if end > len {
        return Err(err());
    }
    Ok(start..end)
}
impl Heap {
    fn get(&self, id: usize) -> Step<&Array> {
        self.objects
            .get(id)
            .ok_or_else(|| invalid("invalid primitive array identity").into())
    }
    pub(super) fn copy(
        &mut self,
        src: Value,
        start: i32,
        dst: Value,
        to: i32,
        len: i32,
    ) -> Step<()> {
        if matches!(src, Value::Int(0) | Value::NullBundle)
            || matches!(dst, Value::Int(0) | Value::NullBundle)
        {
            return Err(Fault::Java(JavaException::NullPointer));
        }
        let (s, d) = (object(src, true)?, object(dst, true)?);
        if self.get(s)?.kind != self.get(d)?.kind {
            return Err(Fault::Java(JavaException::ArrayStore));
        }
        let a = slot(start, len, self.get(s)?.values.len())?;
        let b = slot(to, len, self.get(d)?.values.len())?;
        match s.cmp(&d) {
            std::cmp::Ordering::Equal => self.objects[d].values.copy_within(a, b.start),
            std::cmp::Ordering::Less => {
                let (l, r) = self.objects.split_at_mut(d);
                r[0].values[b].copy_from_slice(&l[s].values[a]);
            }
            std::cmp::Ordering::Greater => {
                let (l, r) = self.objects.split_at_mut(s);
                l[d].values[b].copy_from_slice(&r[0].values[a]);
            }
        }
        Ok(())
    }
    fn allocate(&mut self, kind: Kind, size: i32) -> Step<Value> {
        let n = usize::try_from(size).map_err(|_| Fault::Java(JavaException::NegativeArraySize))?;
        if self.objects.len() >= MAX_OBJECTS || n > MAX_ELEMENTS - self.elements {
            return Err(unsupported("managed array allocation budget exceeded").into());
        }
        let mut values = Vec::new();
        values
            .try_reserve_exact(n)
            .map_err(|_| unsupported("array storage unavailable"))?;
        values.resize(n, 0);
        let id = self.objects.len();
        self.objects.push(Array { kind, values });
        self.elements += n;
        Ok(Value::PrimitiveArray(id))
    }
    pub(super) fn step(
        &mut self,
        w: u16,
        regs: &mut [Value],
        code: &[u16],
        pos: &mut usize,
        program: &ManagedProgram,
        layout: &Layout,
    ) -> Step<bool> {
        let op = w as u8;
        if !matches!(op,0x21|0x23|0x26|0x44|0x47..=0x4b|0x4e..=0x51) {
            return Ok(false);
        }
        let reg = |n: u16| {
            regs.get(usize::from(n))
                .copied()
                .ok_or_else(|| invalid("bad array register"))
        };
        let dst = w >> 8;
        let (out, value) = match op {
            0x21 => (
                dst & 15,
                Value::Int(self.get(object(reg(dst >> 4)?, false)?)?.values.len() as i32),
            ),
            0x23 => {
                let kind = array_type(program, code[*pos])?;
                *pos += 1;
                (dst & 15, self.allocate(kind, integer(reg(dst >> 4)?)?)?)
            }
            0x26 => {
                let site = *pos - 1;
                *pos += 2;
                let table = layout.array_data(site)?;
                let id = object(reg(dst)?, false)?;
                let obj = self.get(id)?;
                let width = usize::from(code[table + 1]);
                let count = usize::from(code[table + 2]) | (usize::from(code[table + 3]) << 16);
                if width != obj.kind.width() {
                    return Err(invalid(
                        "fill-array-data width differs from destination component",
                    )
                    .into());
                }
                if count > obj.values.len() {
                    return Err(Fault::Java(JavaException::ArrayBounds));
                }
                let kind = obj.kind;
                let cell = |i: usize| {
                    let o = table + 4;
                    match width {
                        1 => i32::from((code[o + i / 2] >> ((i % 2) * 8)) as u8),
                        2 => i32::from(code[o + i]),
                        4 => i32::from(code[o + 2 * i]) | (i32::from(code[o + 2 * i + 1]) << 16),
                        _ => unreachable!(),
                    }
                };
                // Reject invalid boolean payloads before touching any element.
                if kind == Kind::Bool && (0..count).any(|i| cell(i) > 1) {
                    return Err(invalid("boolean array data out of range").into());
                }
                for (i, out) in self.objects[id].values[..count].iter_mut().enumerate() {
                    *out = kind.narrow(cell(i))?;
                }
                return Ok(true);
            }
            _ => {
                let spec = code[*pos];
                *pos += 1;
                let op_kind = match op {
                    0x44 | 0x4b => Kind::Int,
                    0x47 | 0x4e => Kind::Bool,
                    0x48 | 0x4f => Kind::Byte,
                    0x49 | 0x50 => Kind::Char,
                    0x4a | 0x51 => Kind::Short,
                    _ => unreachable!(),
                };
                let id = object(reg(spec & 255)?, false)?;
                let ary = self.get(id)?;
                if ary.kind != op_kind {
                    return Err(invalid("array opcode does not match component type").into());
                }
                let i = slot(integer(reg(spec >> 8)?)?, 1, ary.values.len())?.start;
                if op >= 0x4b {
                    self.objects[id].values[i] = op_kind.narrow(integer(reg(dst)?)?)?;
                    return Ok(true);
                }
                (dst, Value::Int(ary.values[i]))
            }
        };
        *regs
            .get_mut(usize::from(out))
            .ok_or_else(|| invalid("bad array destination"))? = value;
        Ok(true)
    }
}
