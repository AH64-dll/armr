//! Checked bounded byte formatting using guest AAPCS64 register/stack or
//! va_list arguments, without native variadic calls or raw host pointers.
//! `render_guest` is shared with the live runtime (crates/armr-runtime).
#[cfg_attr(
    not(any(feature = "native-jit-fixture", feature = "thread-runtime")),
    allow(dead_code)
)]
pub(crate) const NAMES: &[&str] = &[
    "snprintf",
    "sprintf",
    "vsnprintf",
    "vsprintf",
    "__vsnprintf_chk",
    "__vsprintf_chk",
];
mod render {
    use crate::cnumfmt::{digits, float};
    use crate::{DispatchError, Errno, GuestMemory};
    const MAX: usize = 64 * 1024;
    const FIELD: usize = 4096;
    fn fault() -> DispatchError {
        DispatchError::GuestMemory(Errno::FAULT)
    }
    fn unsupported() -> DispatchError {
        DispatchError::FormatUnsupported
    }
    fn limit() -> DispatchError {
        DispatchError::FormatLimit
    }
    fn append(out: &mut Vec<u8>, bytes: &[u8]) -> Result<(), DispatchError> {
        if out.len().checked_add(bytes.len()).is_none_or(|n| n > MAX) {
            return Err(limit());
        }
        out.try_reserve(bytes.len())
            .map_err(|_| DispatchError::GuestMemory(Errno(12)))?;
        out.extend_from_slice(bytes);
        Ok(())
    }
    fn string(
        mem: &impl GuestMemory,
        a: u64,
        n: usize,
        terminate: bool,
    ) -> Result<Vec<u8>, DispatchError> {
        let bound = if terminate {
            n.checked_add(1).ok_or_else(limit)?
        } else {
            n
        };
        let mut out = Vec::new();
        let mut buf = [0u8; 256];
        while out.len() < bound {
            let at = a.checked_add(out.len() as u64).ok_or_else(fault)?;
            let mut k = (bound - out.len()).min(buf.len());
            loop {
                match mem.read(at, &mut buf[..k]) {
                    Ok(()) => break,
                    Err(_) if k > 1 => k /= 2,
                    Err(e) => return Err(DispatchError::GuestMemory(e)),
                }
            }
            if let Some(i) = buf[..k].iter().position(|&b| b == 0) {
                append(&mut out, &buf[..i])?;
                return Ok(out);
            }
            if out.len() + k > n {
                return Err(limit());
            }
            append(&mut out, &buf[..k])?;
        }
        if terminate {
            Err(limit())
        } else {
            Ok(out)
        }
    }
    #[derive(Clone, Copy)]
    struct Va {
        stack: u64,
        gr_top: u64,
        vr_top: u64,
        gr: i32,
        vr: i32,
    }
    impl Va {
        fn read(mem: &impl GuestMemory, a: u64) -> Result<Self, DispatchError> {
            let mut b = [0; 32];
            mem.read(a, &mut b).map_err(DispatchError::GuestMemory)?;
            let q = |i| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
            let gr = i32::from_le_bytes(b[24..28].try_into().unwrap());
            let vr = i32::from_le_bytes(b[28..].try_into().unwrap());
            if !(-64..=0).contains(&gr) || gr % 8 != 0 || !(-128..=0).contains(&vr) || vr % 16 != 0
            {
                return Err(unsupported());
            }
            Ok(Self {
                stack: q(0),
                gr_top: q(8),
                vr_top: q(16),
                gr,
                vr,
            })
        }
        fn wire(self) -> [u8; 32] {
            let mut b = [0; 32];
            b[..8].copy_from_slice(&self.stack.to_le_bytes());
            b[8..16].copy_from_slice(&self.gr_top.to_le_bytes());
            b[16..24].copy_from_slice(&self.vr_top.to_le_bytes());
            b[24..28].copy_from_slice(&self.gr.to_le_bytes());
            b[28..].copy_from_slice(&self.vr.to_le_bytes());
            b
        }
        fn next(&mut self, fp: bool) -> Result<u64, DispatchError> {
            let (off, top, step) = if fp {
                (&mut self.vr, self.vr_top, 16)
            } else {
                (&mut self.gr, self.gr_top, 8)
            };
            if *off < 0 {
                let a = top.checked_sub((-*off) as u64).ok_or_else(fault)?;
                *off += step;
                if a == 0 {
                    return Err(fault());
                }
                Ok(a)
            } else {
                slot(&mut self.stack)
            }
        }
    }
    fn slot(stack: &mut u64) -> Result<u64, DispatchError> {
        if *stack == 0 {
            return Err(fault());
        }
        let a = stack.checked_add(7).ok_or_else(fault)? & !7;
        *stack = a.checked_add(8).ok_or_else(fault)?;
        Ok(a)
    }
    /// The argument registers and stack pointer of the calling guest code.
    pub struct Frame {
        pub general: [u64; 8],
        pub vector: [u64; 8],
        pub sp: u64,
        /// False when the guest changed the FP control register, which makes
        /// floating conversions unsupported.
        pub default_fp_mode: bool,
    }
    /// Where the conversions' arguments are.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum Arguments {
        /// After `named` general-register arguments of a variadic call.
        Variadic { named: usize },
        /// In the AArch64 `va_list` at this address.
        VaList(u64),
    }
    pub struct Rendered {
        pub text: Vec<u8>,
        /// The advanced va_list to store back: address and image.
        pub va_list: Option<(u64, [u8; 32])>,
    }
    pub fn render_guest(
        mem: &impl GuestMemory,
        frame: &Frame,
        format: u64,
        arguments: Arguments,
    ) -> Result<Rendered, DispatchError> {
        let source = match arguments {
            Arguments::Variadic { named } => Source::Direct {
                gr: named,
                vr: 0,
                stack: frame.sp,
            },
            Arguments::VaList(addr) => Source::List {
                addr,
                va: Va::read(mem, addr)?,
            },
        };
        let fmt = string(mem, format, MAX, true)?;
        let mut args = Args {
            mem,
            r: frame,
            source,
        };
        let text = render(&fmt, &mut args)?;
        let va_list = match args.source {
            Source::List { addr, va } => Some((addr, va.wire())),
            Source::Direct { .. } => None,
        };
        Ok(Rendered { text, va_list })
    }
    enum Source {
        Direct { gr: usize, vr: usize, stack: u64 },
        List { addr: u64, va: Va },
    }
    struct Args<'a, M> {
        mem: &'a M,
        r: &'a Frame,
        source: Source,
    }
    impl<M: GuestMemory> Args<'_, M> {
        fn next(&mut self, fp: bool) -> Result<u64, DispatchError> {
            let at = match &mut self.source {
                Source::List { va, .. } => va.next(fp)?,
                Source::Direct { gr, vr, stack } => {
                    if fp && *vr < 8 {
                        let v = self.r.vector[*vr];
                        *vr += 1;
                        return Ok(v);
                    }
                    if !fp && *gr < 8 {
                        let v = self.r.general[*gr];
                        *gr += 1;
                        return Ok(v);
                    }
                    if self.r.sp % 16 != 0 {
                        return Err(fault());
                    }
                    slot(stack)?
                }
            };
            let mut b = [0; 8];
            self.mem
                .read(at, &mut b)
                .map_err(DispatchError::GuestMemory)?;
            Ok(u64::from_le_bytes(b))
        }
    }
    #[derive(Default)]
    struct Flags {
        left: bool,
        plus: bool,
        space: bool,
        alt: bool,
        zero: bool,
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Len {
        Default,
        Hh,
        H,
        L,
        Ll,
        J,
        Z,
        T,
    }
    fn number(fmt: &[u8], i: &mut usize) -> Result<usize, DispatchError> {
        let mut n = 0usize;
        while let Some(&d) = fmt.get(*i).filter(|d| d.is_ascii_digit()) {
            n = n
                .checked_mul(10)
                .and_then(|v| v.checked_add(usize::from(d - b'0')))
                .filter(|v| *v <= FIELD)
                .ok_or_else(limit)?;
            *i += 1;
        }
        Ok(n)
    }
    fn sign(negative: bool, f: &Flags) -> &'static [u8] {
        if negative {
            b"-"
        } else if f.plus {
            b"+"
        } else if f.space {
            b" "
        } else {
            b""
        }
    }
    fn pad(
        out: &mut Vec<u8>,
        prefix: &[u8],
        body: &[u8],
        width: usize,
        flags: &Flags,
        zero: bool,
    ) -> Result<(), DispatchError> {
        let len = prefix.len().checked_add(body.len()).ok_or_else(limit)?;
        if len > FIELD {
            return Err(limit());
        }
        let count = width.saturating_sub(len);
        let zero = zero && flags.zero && !flags.left;
        if !flags.left && !zero {
            append(out, &vec![b' '; count])?
        }
        append(out, prefix)?;
        if zero {
            append(out, &vec![b'0'; count])?
        }
        append(out, body)?;
        if flags.left {
            append(out, &vec![b' '; count])?
        }
        Ok(())
    }
    fn integer(
        out: &mut Vec<u8>,
        raw: u64,
        len: Len,
        conv: u8,
        p: Option<usize>,
        width: usize,
        f: &Flags,
    ) -> Result<(), DispatchError> {
        let signed = matches!(conv, b'd' | b'i');
        let value = match len {
            Len::Default => i64::from(raw as i32),
            Len::Hh => i64::from(raw as i8),
            Len::H => i64::from(raw as i16),
            _ => raw as i64,
        };
        let n = if signed {
            value.unsigned_abs()
        } else {
            match len {
                Len::Default => u64::from(raw as u32),
                Len::Hh => u64::from(raw as u8),
                Len::H => u64::from(raw as u16),
                _ => raw,
            }
        };
        let base = match conv {
            b'o' => 8,
            b'x' | b'X' => 16,
            _ => 10,
        };
        let mut body = if n == 0 && p == Some(0) {
            Vec::new()
        } else {
            digits(n, base, conv == b'X')
        };
        let prefix: &[u8] = if signed {
            sign(value < 0, f)
        } else if f.alt && base == 16 && n != 0 {
            if conv == b'X' {
                b"0X"
            } else {
                b"0x"
            }
        } else {
            b""
        };
        let mut needed = p.unwrap_or(0).saturating_sub(body.len());
        if f.alt && base == 8 && body.first() != Some(&b'0') && needed == 0 {
            needed = 1
        }
        if needed != 0 {
            let mut zeros = vec![b'0'; needed];
            zeros.append(&mut body);
            body = zeros;
        }
        pad(out, prefix, &body, width, f, p.is_none())
    }
    fn render<M: GuestMemory>(fmt: &[u8], a: &mut Args<'_, M>) -> Result<Vec<u8>, DispatchError> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < fmt.len() {
            if fmt[i] != b'%' {
                let start = i;
                while i < fmt.len() && fmt[i] != b'%' {
                    i += 1;
                }
                append(&mut out, &fmt[start..i])?;
                continue;
            }
            i += 1;
            if fmt.get(i) == Some(&b'%') {
                append(&mut out, b"%")?;
                i += 1;
                continue;
            }
            let mut f = Flags::default();
            while let Some(&x) = fmt.get(i) {
                match x {
                    b'-' => f.left = true,
                    b'+' => f.plus = true,
                    b' ' => f.space = true,
                    b'#' => f.alt = true,
                    b'0' => f.zero = true,
                    _ => break,
                }
                i += 1;
            }
            let width = if fmt.get(i) == Some(&b'*') {
                i += 1;
                let n = a.next(false)? as i32;
                if n < 0 {
                    f.left = true
                }
                let n = n.unsigned_abs() as usize;
                if n > FIELD {
                    return Err(limit());
                }
                n
            } else {
                number(fmt, &mut i)?
            };
            let p = if fmt.get(i) == Some(&b'.') {
                i += 1;
                if fmt.get(i) == Some(&b'*') {
                    i += 1;
                    let n = a.next(false)? as i32;
                    if n < 0 {
                        None
                    } else {
                        let n = n as usize;
                        if n > FIELD {
                            return Err(limit());
                        }
                        Some(n)
                    }
                } else {
                    Some(number(fmt, &mut i)?)
                }
            } else {
                None
            };
            let len = match fmt.get(i).copied() {
                Some(b'h') => {
                    i += 1;
                    if fmt.get(i) == Some(&b'h') {
                        i += 1;
                        Len::Hh
                    } else {
                        Len::H
                    }
                }
                Some(b'l') => {
                    i += 1;
                    if fmt.get(i) == Some(&b'l') {
                        i += 1;
                        Len::Ll
                    } else {
                        Len::L
                    }
                }
                Some(b'j') => {
                    i += 1;
                    Len::J
                }
                Some(b'z') => {
                    i += 1;
                    Len::Z
                }
                Some(b't') => {
                    i += 1;
                    Len::T
                }
                Some(b'L') => return Err(unsupported()),
                _ => Len::Default,
            };
            let conv = *fmt.get(i).ok_or_else(unsupported)?;
            i += 1;
            match conv {
                b'd' | b'i' | b'o' | b'u' | b'x' | b'X' => {
                    integer(&mut out, a.next(false)?, len, conv, p, width, &f)?
                }
                b'c' if len == Len::Default => {
                    pad(&mut out, b"", &[a.next(false)? as u8], width, &f, false)?
                }
                b's' if len == Len::Default => {
                    let ptr = a.next(false)?;
                    let body = if ptr == 0 {
                        b"(null)"[..p.unwrap_or(6).min(6)].to_vec()
                    } else {
                        string(a.mem, ptr, p.unwrap_or(MAX), p.is_none())?
                    };
                    pad(&mut out, b"", &body, width, &f, false)?
                }
                b'p' if len == Len::Default => {
                    let ptr = a.next(false)?;
                    if ptr == 0 {
                        pad(&mut out, b"", b"(nil)", width, &f, false)?
                    } else {
                        let mut b = digits(ptr, 16, false);
                        let mut z = vec![b'0'; p.unwrap_or(0).saturating_sub(b.len())];
                        z.append(&mut b);
                        pad(&mut out, b"0x", &z, width, &f, p.is_none())?
                    }
                }
                b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A'
                    if matches!(len, Len::Default | Len::L) =>
                {
                    if !a.r.default_fp_mode {
                        return Err(DispatchError::UnsupportedFpMode);
                    }
                    let x = f64::from_bits(a.next(true)?);
                    let b = float(x, conv, p, f.alt).ok_or_else(limit)?;
                    let mut prefix = sign(x.is_sign_negative(), &f).to_vec();
                    let mut body = b.as_bytes();
                    // Zero padding goes between "0x" and the digits.
                    if matches!(conv, b'a' | b'A') && x.is_finite() {
                        prefix.extend_from_slice(&body[..2]);
                        body = &body[2..];
                    }
                    pad(&mut out, &prefix, body, width, &f, x.is_finite())?
                }
                // %n, positional, %m, wide char, long double unsupported.
                _ => return Err(unsupported()),
            }
        }
        Ok(out)
    }
}
pub use render::{render_guest, Arguments, Frame, Rendered};
#[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
mod typed {
    use super::{render_guest, Arguments, Frame};
    use crate::{DispatchError, GuestMemory};
    use armr_cpu::owned::Registers;
    use armr_memory::AddressSpace;
    pub(crate) struct Prepared {
        dst: u64,
        bytes: Vec<u8>,
        count: u64,
        va: Option<(u64, [u8; 32])>,
    }
    pub(crate) fn prepare(
        name: &str,
        r: &Registers,
        mem: &impl GuestMemory,
    ) -> Result<Prepared, DispatchError> {
        let d = |named| Arguments::Variadic { named };
        let v = Arguments::VaList;
        let (size, obj, fmt, source) = match name {
            "snprintf" => (Some(r.x[1]), None, r.x[2], d(3)),
            "sprintf" => (None, None, r.x[1], d(2)),
            "vsnprintf" => (Some(r.x[1]), None, r.x[2], v(r.x[3])),
            "vsprintf" => (None, None, r.x[1], v(r.x[2])),
            "__vsnprintf_chk" => (Some(r.x[1]), Some(r.x[3]), r.x[4], v(r.x[5])),
            "__vsprintf_chk" => (None, Some(r.x[2]), r.x[3], v(r.x[4])),
            _ => return Err(DispatchError::UnknownImport),
        };
        if size.zip(obj).is_some_and(|(n, o)| n > o) {
            return Err(DispatchError::Fortify);
        }
        let frame = Frame {
            general: std::array::from_fn(|i| r.x[i]),
            vector: std::array::from_fn(|i| r.v[i][0]),
            sp: r.sp,
            default_fp_mode: r.fpcr == 0,
        };
        let rendered = render_guest(mem, &frame, fmt, source)?;
        let (mut bytes, va) = (rendered.text, rendered.va_list);
        let count = bytes.len() as u64;
        if size.is_none() && obj.is_some_and(|n| count + 1 > n) {
            return Err(DispatchError::Fortify);
        }
        let write = size.unwrap_or(count + 1);
        if write == 0 {
            bytes.clear()
        } else {
            bytes.truncate(write.saturating_sub(1).min(count) as usize);
            bytes.push(0)
        }
        Ok(Prepared {
            dst: r.x[0],
            bytes,
            count,
            va,
        })
    }
    impl Prepared {
        pub(crate) fn publish(
            self,
            r: &mut Registers,
            m: &mut AddressSpace,
        ) -> Result<(), DispatchError> {
            GuestMemory::check_write(m, self.dst, self.bytes.len())
                .map_err(DispatchError::GuestMemory)?;
            if let Some((a, b)) = &self.va {
                GuestMemory::check_write(m, *a, b.len()).map_err(DispatchError::GuestMemory)?;
                let end = self
                    .dst
                    .checked_add(self.bytes.len() as u64)
                    .ok_or(DispatchError::GuestMemory(crate::Errno::FAULT))?;
                let vend = a
                    .checked_add(b.len() as u64)
                    .ok_or(DispatchError::GuestMemory(crate::Errno::FAULT))?;
                if !self.bytes.is_empty() && self.dst < vend && *a < end {
                    return Err(DispatchError::FormatUnsupported);
                }
            }
            GuestMemory::write(m, self.dst, &self.bytes).map_err(DispatchError::GuestMemory)?;
            if let Some((a, b)) = self.va {
                GuestMemory::write(m, a, &b).map_err(DispatchError::GuestMemory)?
            }
            r.x[0] = self.count;
            Ok(())
        }
    }
}
#[cfg(any(feature = "native-jit-fixture", feature = "thread-runtime"))]
pub(crate) use typed::prepare;
