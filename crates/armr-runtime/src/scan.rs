//! The `scanf` engine: `sscanf`, and `fscanf` through the C++ stdio module.
//! Results are staged and stored only when the whole call succeeded.
use crate::call::{Call, Outcome};
use crate::numbers;
use crate::{Host, Registers};

/// Longest format, input, and single field.
const TEXT: u64 = 64 * 1024 + 1;
const FIELD: usize = 4096;

pub struct Scanned {
    pub consumed: usize,
    /// Number of assignments, or -1 for the end of the input, as x0.
    pub result: u64,
}

struct Conversion {
    suppressed: bool,
    width: Option<usize>,
    /// Bytes of an integer destination; for floats 8 means `double`.
    bytes: usize,
    kind: u8,
    set: [bool; 256],
}

fn space(byte: u8) -> bool {
    matches!(byte, 9..=13 | b' ')
}

/// Parses the conversion after a `%` and moves `at` past it.
fn conversion(format: &[u8], at: &mut usize) -> Result<Conversion, String> {
    const END: &str = "sscanf format ends inside a conversion";
    let peek = |at: usize| format.get(at).copied();
    let suppressed = peek(*at) == Some(b'*');
    *at += usize::from(suppressed);
    let mut width = None;
    while let Some(digit @ b'0'..=b'9') = peek(*at) {
        let value = width.unwrap_or(0) * 10 + usize::from(digit - b'0');
        if value > FIELD {
            return Err("sscanf field width exceeds the native bound".into());
        }
        width = Some(value);
        *at += 1;
    }
    if width == Some(0) {
        return Err("sscanf field width must be nonzero".into());
    }
    let length_start = *at;
    let bytes = match (peek(*at), peek(*at + 1)) {
        (Some(b'h'), Some(b'h')) => 1,
        (Some(b'h'), _) => 2,
        (Some(b'l' | b'j' | b'z' | b't'), _) => 8,
        (Some(b'L'), _) => return Err("sscanf long double is unsupported".into()),
        _ => 4,
    };
    if bytes != 4 {
        let double =
            matches!((peek(*at), peek(*at + 1)), (Some(b'h' | b'l'), next) if next == peek(*at));
        *at += 1 + usize::from(double);
    }
    let sized = *at != length_start;
    let kind = peek(*at).ok_or(END)?;
    *at += 1;
    let mut set = [false; 256];
    match kind {
        b'd' | b'i' | b'o' | b'u' | b'x' | b'X' | b'p' => {}
        b'n' if suppressed || width.is_some() => {
            return Err("sscanf rejects suppressed or width-qualified percent-n".into())
        }
        b'n' => {}
        b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' if bytes >= 4 => {}
        b'c' | b's' if !sized => {}
        b'[' if !sized => {
            let negated = peek(*at) == Some(b'^');
            *at += usize::from(negated);
            let first = *at;
            loop {
                let member = peek(*at).ok_or("sscanf scanset is missing a closing bracket")?;
                *at += 1;
                match (member, peek(*at)) {
                    (b']', _) if *at - 1 != first => break,
                    // "a-z"; a '-' at either end stands for itself.
                    (b'-', Some(high)) if high != b']' && *at - 1 != first => {
                        set[usize::from(format[*at - 2])..]
                            .iter_mut()
                            .take(
                                (usize::from(high) + 1)
                                    .saturating_sub(usize::from(format[*at - 2])),
                            )
                            .for_each(|m| *m = true);
                        *at += 1;
                    }
                    _ => set[usize::from(member)] = true,
                }
            }
            if negated {
                set.iter_mut().for_each(|m| *m = !*m);
            }
        }
        _ => return Err("sscanf encountered an unsupported conversion".into()),
    }
    Ok(Conversion {
        suppressed,
        width,
        bytes: if kind == b'p' { 8 } else { bytes },
        kind,
        set,
    })
}

struct Store {
    address: u64,
    bytes: Vec<u8>,
    provenance: String,
}

/// The output pointers: x2 to x7, then the caller's stack.
struct Outputs<'a> {
    host: &'a Host,
    registers: &'a Registers,
    next: usize,
}
impl Outputs<'_> {
    fn next(&mut self) -> Result<(u64, String), String> {
        let index = self.next;
        self.next += 1;
        if index < 6 {
            return Ok((self.registers.x[index + 2], format!("x{}", index + 2)));
        }
        let offset = (index as u64 - 6) * 8;
        let value = self
            .registers
            .sp
            .checked_add(offset)
            .and_then(|address| self.host.read_u64(address))
            .ok_or("sscanf could not read an AArch64 variadic stack argument")?;
        Ok((value, format!("stack+{offset}")))
    }
}

/// Little-endian bytes of an integer that must fit its destination.
fn fitted(value: u64, signed: bool, bytes: usize) -> Result<Vec<u8>, String> {
    let bits = 8 * bytes as u32;
    let fits = bytes == 8
        || if signed {
            let value = value as i64;
            value >> (bits - 1) == 0 || value >> (bits - 1) == -1
        } else {
            value >> bits == 0
        };
    if !fits {
        return Err("sscanf value does not fit its guest destination".into());
    }
    Ok(value.to_le_bytes()[..bytes].to_vec())
}

pub fn scan(
    host: &Host,
    registers: &Registers,
    input: &[u8],
    format: &[u8],
) -> Result<Scanned, String> {
    // A bad format must not have stored anything, so check all of it first.
    let mut at = 0;
    while at < format.len() {
        at += 1;
        if format[at - 1] == b'%' {
            if format.get(at) == Some(&b'%') {
                at += 1;
            } else {
                conversion(format, &mut at)?;
            }
        }
    }
    let mut outputs = Outputs {
        host,
        registers,
        next: 0,
    };
    let mut stores: Vec<Store> = Vec::new();
    let (mut at, mut used, mut index) = (0, 0, 0);
    let mut assigned = 0i64;
    let mut any = false;
    // Some(true): the input ended; Some(false): it did not match.
    let mut stopped = None;
    while at < format.len() {
        let literal = format[at];
        if space(literal) {
            at += 1;
            used += input[used..].iter().take_while(|b| space(**b)).count();
            continue;
        }
        let percent = literal == b'%';
        if !percent || format.get(at + 1) == Some(&b'%') {
            at += 1 + usize::from(percent);
            match input.get(used) {
                Some(&byte) if byte == literal => used += 1,
                other => {
                    stopped = Some(other.is_none());
                    break;
                }
            }
            continue;
        }
        let offset = at;
        at += 1;
        let conversion = conversion(format, &mut at)?;
        let kind = conversion.kind;
        if !matches!(kind, b'c' | b'n' | b'[') {
            used += input[used..].iter().take_while(|b| space(**b)).count();
        }
        let output = if conversion.suppressed {
            None
        } else {
            Some(outputs.next()?)
        };
        let rest = &input[used..];
        let field = &rest[..rest.len().min(conversion.width.unwrap_or(FIELD))];
        let (count, bytes) = if kind == b'n' {
            (0, fitted(used as u64, true, conversion.bytes)?)
        } else if field.is_empty() {
            stopped = Some(true);
            break;
        } else {
            match kind {
                b'c' => {
                    let count = conversion.width.unwrap_or(1);
                    if rest.len() < count {
                        stopped = Some(true);
                        break;
                    }
                    (count, rest[..count].to_vec())
                }
                b's' | b'[' => {
                    let member = |b: &&u8| {
                        if kind == b's' {
                            !space(**b)
                        } else {
                            conversion.set[usize::from(**b)]
                        }
                    };
                    let count = field.iter().take_while(member).count();
                    if conversion.width.is_none()
                        && count == FIELD
                        && rest.get(count).as_ref().is_some_and(member)
                    {
                        return Err("sscanf string field exceeds the native bound".into());
                    }
                    let mut bytes = field[..count].to_vec();
                    bytes.push(0);
                    (count, bytes)
                }
                b'd' | b'i' | b'o' | b'u' | b'x' | b'X' | b'p' => {
                    let base = match kind {
                        b'i' => 0,
                        b'o' => 8,
                        b'x' | b'X' | b'p' => 16,
                        _ => 10,
                    };
                    let signed = matches!(kind, b'd' | b'i');
                    let parsed = numbers::integer(field, 1, base, !signed);
                    if parsed.range {
                        return Err("sscanf integer exceeds the native bound".into());
                    }
                    let bytes = if parsed.used == 0 || conversion.suppressed {
                        Vec::new()
                    } else {
                        fitted(parsed.value, signed, conversion.bytes)?
                    };
                    (parsed.used, bytes)
                }
                _ => {
                    let double = conversion.bytes == 8;
                    let parsed = numbers::float(field, !double);
                    let bytes = if double {
                        parsed.value.to_le_bytes().to_vec()
                    } else {
                        (parsed.value as f32).to_le_bytes().to_vec()
                    };
                    (parsed.used, bytes)
                }
            }
        };
        if kind != b'n' && count == 0 {
            stopped = Some(false);
            break;
        }
        used += count;
        any = true;
        if let Some((address, source)) = output {
            stores.push(Store {
                address,
                bytes,
                provenance: format!(
                    "conversion={index} format-offset={offset} %{} argument={source}",
                    kind as char
                ),
            });
            assigned += i64::from(kind != b'n');
        }
        index += 1;
    }
    for store in &stores {
        if store.address == 0 || !host.writable(store.address, store.bytes.len()) {
            return Err(format!(
                "sscanf output pointer is not writable guest memory {} range={}",
                store.provenance,
                host.describe(store.address, store.bytes.len())
            ));
        }
    }
    for store in &stores {
        if !host.write(store.address, &store.bytes) {
            return Err("sscanf could not write a validated guest output".into());
        }
    }
    let ended_early = stopped == Some(true) && !any;
    Ok(Scanned {
        consumed: used,
        result: if ended_early { -1 } else { assigned } as u64,
    })
}

pub fn sscanf(c: &mut Call) -> Outcome {
    let input = c
        .host
        .string(c.x(0), TEXT)
        .ok_or("sscanf could not read the guest input")?;
    let format = c
        .host
        .string(c.x(1), TEXT)
        .ok_or("sscanf could not read the guest format")?;
    let scanned = scan(c.host, c.registers, &input, &format)?;
    c.ret(scanned.result)
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;
    fn scan(guest: &Guest, input: &str, format: &str) -> Result<i64, String> {
        guest.write(guest.data, format!("{input}\0").as_bytes());
        guest.write(guest.data + 512, format!("{format}\0").as_bytes());
        let mut args = vec![guest.data, guest.data + 512];
        args.extend((0..6).map(|i| guest.data + 1024 + 64 * i));
        guest.try_call("sscanf", &args).map(|r| r as i64)
    }
    #[test]
    fn conversions() {
        let g = Guest::new();
        let out = |i: u64, n| g.bytes(g.data + 1024 + 64 * i, n);
        assert_eq!(scan(&g, " 12,-0x1Fz", "%d,%i%c"), Ok(3));
        assert_eq!(out(0, 4), 12i32.to_le_bytes());
        assert_eq!(out(1, 4), (-31i32).to_le_bytes());
        assert_eq!(out(2, 1), b"z");
        assert_eq!(scan(&g, "ab-]c 1.5 2.5e1", "%[]a-c-]%n %f %lf"), Ok(3));
        assert_eq!(out(0, 6), b"ab-]c\0");
        assert_eq!(out(1, 4), 5i32.to_le_bytes());
        assert_eq!(out(2, 4), 1.5f32.to_le_bytes());
        assert_eq!(out(3, 8), 25.0f64.to_le_bytes());
        assert_eq!(scan(&g, "key=value;", "%[^=]=%3s%*s"), Ok(2));
        assert_eq!(out(1, 4), b"val\0");
        assert_eq!(scan(&g, "100% 0x7f", "%hhu%% %p"), Ok(2));
        assert_eq!(out(1, 8), 0x7fu64.to_le_bytes());
    }
    #[test]
    fn failures() {
        let g = Guest::new();
        assert_eq!(scan(&g, "", "%d"), Ok(-1));
        assert_eq!(scan(&g, "x", "%d"), Ok(0));
        assert_eq!(scan(&g, "5", "%d %d"), Ok(1));
        // Nothing is stored when a later conversion is bad.
        g.write(g.data + 1024, &[9; 4]);
        for (input, format) in [
            ("7", "%d %q"),
            ("7 300", "%d %hhu"),
            ("7 99999999999999999999", "%d %ld"),
            ("7", "%d%[a"),
            ("7", "%d %5"),
        ] {
            assert!(scan(&g, input, format).is_err(), "{format}");
            assert_eq!(g.bytes(g.data + 1024, 4), [9; 4], "{format}");
        }
        assert!(g.try_call("sscanf", &[g.data, 0]).is_err());
    }
}
