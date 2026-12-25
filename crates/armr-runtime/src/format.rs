//! The `printf` family. The conversions are `armr-bionic`'s; this file has
//! the guest signatures and output rules.
use crate::call::{Call, Outcome};
use crate::{Host, Registers};
use armr_bionic::format::{render_guest, Arguments, Frame};
use armr_bionic::DispatchError;

fn message(error: DispatchError) -> String {
    match error {
        DispatchError::FormatUnsupported => "format has an unsupported conversion".into(),
        DispatchError::FormatLimit => "format or result exceeds the native bound".into(),
        DispatchError::GuestMemory(_) => {
            "format, va_list or argument is not readable guest memory".into()
        }
        other => format!("format failed: {other:?}"),
    }
}
fn render(
    host: &Host,
    registers: &Registers,
    format: u64,
    arguments: Arguments,
) -> Result<Vec<u8>, String> {
    let frame = Frame {
        general: registers.x,
        vector: registers.v.map(|v| v[0]),
        sp: registers.sp,
        default_fp_mode: true,
    };
    let rendered = render_guest(host, &frame, format, arguments).map_err(message)?;
    match rendered.va_list {
        Some((address, image)) if !host.write(address, &image) => {
            Err("format could not update the va_list".into())
        }
        _ => Ok(rendered.text),
    }
}
pub fn variadic(
    host: &Host,
    registers: &Registers,
    named: usize,
    format: u64,
) -> Result<Vec<u8>, String> {
    if named > registers.x.len() {
        return Err("variadic call formatting configuration is invalid".into());
    }
    render(host, registers, format, Arguments::Variadic { named })
}
pub fn va_list(host: &Host, format: u64, list: u64) -> Result<Vec<u8>, String> {
    render(host, &Registers::default(), format, Arguments::VaList(list))
}

/// Stores as much of `text` as fits in `capacity` bytes, always terminated,
/// and returns the full length like `snprintf`.
fn finish(c: &mut Call, to: u64, capacity: u64, mut text: Vec<u8>, name: &str) -> Outcome {
    let length = text.len() as u64;
    if capacity > 0 {
        text.truncate((capacity - 1).min(length) as usize);
        text.push(0);
        if to == 0 || !c.host.write(to, &text) {
            return Err(format!("{name} could not write the guest output"));
        }
    }
    c.ret(length)
}
pub fn sprintf(c: &mut Call) -> Outcome {
    let text = variadic(c.host, c.registers, 2, c.x(1))?;
    finish(c, c.x(0), u64::MAX, text, "sprintf")
}
pub fn snprintf(c: &mut Call) -> Outcome {
    let text = variadic(c.host, c.registers, 3, c.x(2))?;
    finish(c, c.x(0), c.x(1), text, "snprintf")
}
pub fn vsnprintf(c: &mut Call) -> Outcome {
    let text = va_list(c.host, c.x(2), c.x(3))?;
    finish(c, c.x(0), c.x(1), text, "vsnprintf")
}
/// `__vsnprintf_chk(dst, len, flags, dst_size, format, args)`.
pub fn vsnprintf_chk(c: &mut Call) -> Outcome {
    let text = va_list(c.host, c.x(4), c.x(5))?;
    finish(c, c.x(0), c.x(1), text, "__vsnprintf_chk")
}
/// `__vsprintf_chk(dst, flags, dst_size, format, args)`.
pub fn vsprintf_chk(c: &mut Call) -> Outcome {
    let text = va_list(c.host, c.x(3), c.x(4))?;
    if text.len() as u64 >= c.x(2) {
        return Err("__vsprintf_chk prevented a write past the guest output buffer".into());
    }
    finish(c, c.x(0), c.x(2), text, "__vsprintf_chk")
}
/// A guest `printf` goes to the host console.
pub fn printf(c: &mut Call) -> Outcome {
    use std::io::Write;
    let text = variadic(c.host, c.registers, 1, c.x(0))?;
    let mut console = std::io::stdout().lock();
    let _ = console.write_all(&text).and_then(|()| console.flush());
    c.ret(text.len() as u64)
}
fn allocated(c: &mut Call, text: Vec<u8>, name: &str) -> Outcome {
    let result = c.x(0);
    let Some(buffer) = c.host.allocate(text.len() as u64 + 1, false) else {
        c.host.write_u64(result, 0);
        return c.ret_int(-1);
    };
    if !c.host.write_u64(result, buffer) {
        c.host.release(buffer);
        return Err(format!("{name} could not store the guest pointer"));
    }
    finish(c, buffer, u64::MAX, text, name)
}
pub fn vasprintf(c: &mut Call) -> Outcome {
    let text = va_list(c.host, c.x(1), c.x(2))?;
    allocated(c, text, "vasprintf")
}
pub fn asprintf(c: &mut Call) -> Outcome {
    let text = variadic(c.host, c.registers, 2, c.x(1))?;
    allocated(c, text, "asprintf")
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::{oracle, Guest, Rng};

    /// Random formats and values must give exactly what the host C library
    /// prints, for the conversions both define.
    #[test]
    fn matches_the_c_library() {
        let guest = Guest::new();
        let mut rng = Rng(0x9e37_79b9);
        for _ in 0..40_000 {
            let mut spec = String::from("%");
            for flag in ['-', '+', ' ', '#', '0'] {
                if rng.below(4) == 0 {
                    spec.push(flag);
                }
            }
            if rng.below(2) == 0 {
                spec += &(1 + rng.below(30)).to_string();
            }
            if rng.below(2) == 0 {
                spec += &format!(".{}", rng.below(20));
            }
            let mut r = crate::Registers::default();
            let to = guest.data + 0x1000;
            (r.x[0], r.x[1], r.x[2]) = (to, 4096, guest.data);
            let expected = if rng.below(2) == 0 {
                spec += "ll";
                spec.push(b"diuoxX"[rng.below(6) as usize] as char);
                let value = rng.integer();
                r.x[3] = value;
                oracle::integer(&spec, value)
            } else {
                spec.push(b"fFeEgG"[rng.below(6) as usize] as char);
                let value = rng.float();
                r.v[0][0] = value.to_bits();
                // glibc prints the sign of a NaN from the bit; so does bionic.
                oracle::double(&spec, value)
            };
            guest.write(guest.data, format!("{spec}\0").as_bytes());
            guest.run("snprintf", &mut r).unwrap();
            let got = guest.bytes(to, r.x[0]);
            assert_eq!(
                String::from_utf8_lossy(&got),
                expected,
                "{spec} {:x?} {:?}",
                r.x[3],
                f64::from_bits(r.v[0][0])
            );
        }
    }
    #[test]
    fn hex_floats_match_for_normal_numbers() {
        let guest = Guest::new();
        let mut rng = Rng(7);
        for _ in 0..5_000 {
            let value = rng.float();
            if value.is_subnormal() {
                continue;
            }
            let spec =
                ["%a", "%A", "%.3a", "%30a", "%-30.1a|", "%030a", "%.15a"][rng.below(7) as usize];
            let mut r = crate::Registers::default();
            (r.x[0], r.x[1], r.x[2]) = (guest.data + 256, 4096, guest.data);
            r.v[0][0] = value.to_bits();
            guest.write(guest.data, format!("{spec}\0").as_bytes());
            guest.run("snprintf", &mut r).unwrap();
            let got = guest.bytes(guest.data + 256, r.x[0]);
            assert_eq!(
                String::from_utf8_lossy(&got),
                oracle::double(spec, value),
                "{spec} {value:?}"
            );
        }
    }
    #[test]
    fn truncates_terminates_and_checks_bounds() {
        let guest = Guest::new();
        guest.write(guest.data, b"%s-%d %c%%\0hello\0");
        let mut r = crate::Registers::default();
        let to = guest.data + 256;
        (r.x[0], r.x[1], r.x[2]) = (to, 6, guest.data);
        (r.x[3], r.x[4], r.x[5]) = (guest.data + 11, -7i64 as u64, u64::from(b'z'));
        guest.write(to, b"########");
        guest.run("snprintf", &mut r).unwrap();
        assert_eq!(r.x[0], 11);
        assert_eq!(guest.bytes(to, 8), b"hello\0##");
        // Nothing may be written for size 0, not even through a null pointer.
        (r.x[0], r.x[1]) = (0, 0);
        guest.run("snprintf", &mut r).unwrap();
        assert_eq!(r.x[0], 11);
        guest.write(guest.data, b"%n\0");
        assert!(guest.run("snprintf", &mut r).is_err());
    }
}
