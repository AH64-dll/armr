//! Bounded JNI method/field descriptors and AArch64 guest argument decoding.
//! Guest C varargs promote Java float to double. A-form jvalue records do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbiError {
    Descriptor,
    Bounds,
    InvalidVaList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Boolean,
    Byte,
    Char,
    Short,
    Int,
    Long,
    Float,
    Double,
    Object,
    Void,
}

impl Kind {
    fn primitive(b: u8) -> Option<Self> {
        Some(match b {
            b'Z' => Self::Boolean,
            b'B' => Self::Byte,
            b'C' => Self::Char,
            b'S' => Self::Short,
            b'I' => Self::Int,
            b'J' => Self::Long,
            b'F' => Self::Float,
            b'D' => Self::Double,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature<'a> {
    pub parameters: Vec<&'a str>,
    pub returns: &'a str,
}

fn take_type<'a>(tail: &mut &'a str, allow_void: bool) -> Result<(&'a str, Kind), AbiError> {
    let s = *tail;
    let dims = s.bytes().take_while(|b| *b == b'[').count();
    let b = *s.as_bytes().get(dims).ok_or(AbiError::Descriptor)?;
    if dims > 255 {
        return Err(AbiError::Descriptor);
    }
    let (after, kind) = if b == b'L' {
        let name = &s[dims + 1..];
        let end = name.find(';').ok_or(AbiError::Descriptor)?;
        if name[..end]
            .split('/')
            .any(|s| s.is_empty() || s.bytes().any(|b| matches!(b, b'.' | b'[' | 0)))
        {
            return Err(AbiError::Descriptor);
        }
        (dims + end + 2, Kind::Object)
    } else if b == b'V' && dims == 0 && allow_void {
        (1, Kind::Void)
    } else {
        (dims + 1, Kind::primitive(b).ok_or(AbiError::Descriptor)?)
    };
    *tail = &s[after..];
    Ok((&s[..after], if dims == 0 { kind } else { Kind::Object }))
}

pub fn field_kind(descriptor: &str) -> Result<Kind, AbiError> {
    let mut s = descriptor;
    if s.len() > 1024 {
        return Err(AbiError::Descriptor);
    }
    let (_, kind) = take_type(&mut s, false)?;
    if s.is_empty() {
        Ok(kind)
    } else {
        Err(AbiError::Descriptor)
    }
}

pub fn method_signature(signature: &str, is_static: bool) -> Result<Signature<'_>, AbiError> {
    if signature.len() > 1024 {
        return Err(AbiError::Descriptor);
    }
    let mut s = signature.strip_prefix('(').ok_or(AbiError::Descriptor)?;
    let mut parameters = Vec::new();
    let mut slots: usize = usize::from(!is_static);
    while !s.starts_with(')') {
        let (desc, kind) = take_type(&mut s, false)?;
        slots += if matches!(kind, Kind::Long | Kind::Double) {
            2
        } else {
            1
        };
        if slots > 255 {
            return Err(AbiError::Descriptor);
        }
        parameters.push(desc);
    }
    s = &s[1..];
    let (returns, _) = take_type(&mut s, true)?;
    if !s.is_empty() {
        return Err(AbiError::Descriptor);
    }
    Ok(Signature {
        parameters,
        returns,
    })
}

/// The implementer must completely fill the requested bytes or return false,
/// checking the guest mapping and read permission (no host pointer casts).
pub trait ReadGuest {
    fn read(&self, address: u64, bytes: &mut [u8]) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawArg {
    pub kind: Kind,
    pub bits: u64,
}

fn narrow(k: Kind, bits: u64, promoted: bool) -> u64 {
    match k {
        Kind::Boolean | Kind::Byte => bits & 0xff,
        Kind::Short | Kind::Char => bits & 0xffff,
        Kind::Int => bits & 0xffff_ffff,
        Kind::Float if promoted => u64::from((f64::from_bits(bits) as f32).to_bits()),
        Kind::Float => bits & 0xffff_ffff,
        _ => bits,
    }
}

fn read_at<const N: usize>(mem: &impl ReadGuest, at: u64) -> Result<[u8; N], AbiError> {
    let mut bytes = [0; N];
    if at == 0 || at.checked_add((N - 1) as u64).is_none() || !mem.read(at, &mut bytes) {
        return Err(AbiError::Bounds);
    }
    Ok(bytes)
}

pub fn read_jvalues(
    mem: &impl ReadGuest,
    base: u64,
    sig: &Signature<'_>,
) -> Result<Vec<RawArg>, AbiError> {
    sig.parameters
        .iter()
        .enumerate()
        .map(|(i, desc)| {
            if base == 0 {
                return Err(AbiError::Bounds);
            }
            let kind = field_kind(desc)?;
            let at = base
                .checked_add((i as u64).checked_mul(8).ok_or(AbiError::Bounds)?)
                .ok_or(AbiError::Bounds)?;
            let bits = u64::from_le_bytes(read_at(mem, at)?);
            Ok(RawArg {
                kind,
                bits: narrow(kind, bits, false),
            })
        })
        .collect()
}

pub fn read_varargs(
    mem: &impl ReadGuest,
    base: u64,
    sig: &Signature<'_>,
) -> Result<Vec<RawArg>, AbiError> {
    let b = read_at::<32>(mem, base)?;
    let word = |n: usize| u64::from_le_bytes(b[n..n + 8].try_into().expect("fixed va_list layout"));
    let offset =
        |n: usize| i32::from_le_bytes(b[n..n + 4].try_into().expect("fixed va_list layout"));
    let (mut stack, gr, vr) = (word(0), word(8), word(16));
    let (mut go, mut vo) = (offset(24), offset(28));
    if !(-64..=0).contains(&go) || go % 8 != 0 || !(-128..=0).contains(&vo) || vo % 16 != 0 {
        return Err(AbiError::InvalidVaList);
    }
    sig.parameters
        .iter()
        .map(|desc| {
            let kind = field_kind(desc)?;
            let (top, cursor, stride) = if matches!(kind, Kind::Float | Kind::Double) {
                (vr, &mut vo, 16)
            } else {
                (gr, &mut go, 8)
            };
            let at = if *cursor < 0 {
                let pos = top
                    .checked_sub(cursor.unsigned_abs().into())
                    .ok_or(AbiError::Bounds)?;
                *cursor += stride;
                pos
            } else {
                let pos = stack;
                stack = pos.checked_add(8).ok_or(AbiError::Bounds)?;
                pos
            };
            let bits = u64::from_le_bytes(read_at(mem, at)?);
            Ok(RawArg {
                kind,
                bits: narrow(kind, bits, true),
            })
        })
        .collect()
}
