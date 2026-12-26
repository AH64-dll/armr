//! Android's `liblog` and `syslog`. Messages go to the host's stderr as
//! `I/tag: message`, one line at a time.
use crate::call::{Call, Outcome, Stop};
use crate::format;
use std::io::Write as _;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

const TAG: u64 = 256;
const MESSAGE: u64 = 1 << 20;
/// Android priorities 0 to 8 and syslog's 0 to 7.
const PRIORITIES: &[u8; 9] = b"??VDIWEF?";
const SYSLOG: &[u8; 8] = b"EACEWNID";

#[derive(Default)]
pub struct Log {
    lines: AtomicUsize,
    identity: Mutex<Vec<u8>>,
    /// One bit for each priority that `setlogmask` turned off.
    masked: AtomicU64,
}

impl Log {
    pub fn count(&self) -> usize {
        self.lines.load(Ordering::Relaxed)
    }
    fn line(&self, level: u8, tag: &[u8], message: &[u8]) {
        let separator: &[u8] = if tag.is_empty() { b"" } else { b": " };
        let line = [&[level, b'/'], tag, separator, message, b"\n"].concat();
        let _ = std::io::stderr().write_all(&line);
        self.lines.fetch_add(1, Ordering::Relaxed);
    }
}

fn text(c: &Call, address: u64, limit: u64, what: &str) -> Result<Vec<u8>, String> {
    if address == 0 {
        return Err(format!("guest log {what} is null"));
    }
    match c.host.string_length(address, limit) {
        (length, Stop::Terminator) => c.host.bytes(address, length),
        (_, Stop::Bound) => Err(format!("guest log {what} exceeds its bound")),
        (_, Stop::Unreadable) => Err(format!("guest log {what} is unreadable")),
    }
}
fn level(priority: u64) -> Result<u8, String> {
    // The argument is an int; the upper half of the register is undefined.
    PRIORITIES
        .get(priority as u32 as usize)
        .copied()
        .ok_or_else(|| "guest log priority is invalid".into())
}
/// Prints one record; on failure x0 is -1, as liblog reports it.
fn record(
    c: &mut Call,
    priority: u64,
    tag: u64,
    message: impl FnOnce(&Call) -> Result<Vec<u8>, String>,
) -> Result<u64, String> {
    let parts = level(priority).and_then(|level| {
        let tag = text(c, tag, TAG + 1, "tag")?;
        Ok((level, tag, message(c)?))
    });
    if parts.is_err() {
        c.registers.x[0] = u64::from(u32::MAX);
    }
    let (level, tag, message) = parts?;
    c.runtime.log.line(level, &tag, &message);
    trace(c, level, &tag, &message);
    Ok(message.len() as u64)
}

/// `ISOMR_LOG_STACK=1`: for exceptions and Unity errors, prints the code
/// addresses on the guest stack and the thread's latest JNI calls, which
/// often include the one whose null result was used.
fn trace(c: &Call, level: u8, tag: &[u8], message: &[u8]) {
    const LIMIT: usize = 12;
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| std::env::var("ISOMR_LOG_STACK").is_ok_and(|v| v.starts_with('1')));
    static TRACES: AtomicUsize = AtomicUsize::new(0);
    let exception = message.windows(9).any(|word| word == b"Exception");
    if !*ENABLED
        || !(exception || level == b'E' && tag == b"Unity")
        || TRACES.fetch_add(1, Ordering::Relaxed) >= LIMIT
    {
        return;
    }
    let registers = &c.registers;
    let mut line = format!(
        "ISOMR_LOG_STACK lr={:x} sp={:x}",
        registers.saved[11], registers.sp
    );
    let mut stack = [0; 2048];
    if c.host.read(registers.sp, &mut stack) {
        let words = stack
            .chunks_exact(8)
            .map(|word| u64::from_le_bytes(word.try_into().expect("8 bytes")));
        // Where the loader places guest modules.
        let code = words.filter(|w| (0x40_0000_0000..=0x43_0000_0000).contains(w) && w % 4 == 0);
        for word in code.take(16) {
            line += &format!(" <{word:x}>");
        }
    }
    crate::log(&line);
    let calls = c.host.jni_notes(32);
    if !calls.is_empty() {
        crate::log(&format!("ISOMR_LOG_JNITAIL {calls}"));
    }
}

pub fn write(c: &mut Call) -> Outcome {
    let message = c.x(2);
    record(c, c.x(0), c.x(1), |c| text(c, message, MESSAGE, "message"))?;
    c.ret(1)
}
/// `__android_log_buf_write(buffer, priority, tag, message)`
pub fn buf_write(c: &mut Call) -> Outcome {
    let message = c.x(3);
    record(c, c.x(1), c.x(2), |c| text(c, message, MESSAGE, "message"))?;
    c.ret(1)
}
pub fn print(c: &mut Call) -> Outcome {
    let format = c.x(2);
    let length = record(c, c.x(0), c.x(1), |c| {
        format::variadic(c.host, c.registers, 3, format)
    })?;
    c.ret(length)
}
/// `__android_log_buf_print(buffer, priority, tag, format, ...)`
pub fn buf_print(c: &mut Call) -> Outcome {
    let format = c.x(3);
    let length = record(c, c.x(1), c.x(2), |c| {
        format::variadic(c.host, c.registers, 4, format)
    })?;
    c.ret(length)
}
pub fn vprint(c: &mut Call) -> Outcome {
    let (format, list) = (c.x(2), c.x(3));
    let length = record(c, c.x(0), c.x(1), |c| format::va_list(c.host, format, list))?;
    c.ret(length)
}
/// `__android_log_is_loggable(priority, tag, default)`; no tag has a level of
/// its own here.
pub fn is_loggable(c: &mut Call) -> Outcome {
    c.ret(u64::from(c.x(0) as i32 >= c.x(2) as i32))
}
/// `__android_log_assert(condition, tag, format, ...)` ends the process.
pub fn assert(c: &mut Call) -> Outcome {
    let message = if c.x(2) != 0 {
        format::variadic(c.host, c.registers, 3, c.x(2))?
    } else if c.x(0) != 0 {
        let condition = text(c, c.x(0), MESSAGE, "message")?;
        [b"Assertion failed: ", &condition[..]].concat()
    } else {
        b"Unspecified assertion failed".to_vec()
    };
    let tag = if c.x(1) == 0 {
        Vec::new()
    } else {
        text(c, c.x(1), TAG + 1, "tag")?
    };
    c.runtime.log.line(b'F', &tag, &message);
    Err(format!(
        "guest called __android_log_assert: {}",
        String::from_utf8_lossy(&message)
    ))
}
/// A null message clears the pending one.
pub fn set_abort_message(c: &mut Call) -> Outcome {
    let message = if c.x(0) == 0 {
        Vec::new()
    } else {
        text(c, c.x(0), MESSAGE, "message")?
    };
    c.runtime.log.line(b'F', b"abort_message", &message);
    c.ret(0)
}

pub fn openlog(c: &mut Call) -> Outcome {
    let identity = if c.x(0) == 0 {
        Vec::new()
    } else {
        text(c, c.x(0), TAG + 1, "tag")?
    };
    *c.runtime
        .log
        .identity
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = identity;
    Ok(())
}
pub fn closelog(_: &mut Call) -> Outcome {
    Ok(())
}
/// Sets which priorities `syslog` prints; 0 only asks.
pub fn setlogmask(c: &mut Call) -> Outcome {
    let masked = &c.runtime.log.masked;
    let mask = c.x(0) & 0xff;
    let old = if mask == 0 {
        masked.load(Ordering::Relaxed)
    } else {
        masked.swap(!mask & 0xff, Ordering::Relaxed)
    };
    c.ret(!old & 0xff)
}
fn system(c: &Call, message: &[u8]) -> Outcome {
    let priority = (c.x(0) & 7) as usize;
    let log = &c.runtime.log;
    if (log.masked.load(Ordering::Relaxed) >> priority) & 1 == 0 {
        let identity = log.identity.lock().unwrap_or_else(PoisonError::into_inner);
        log.line(SYSLOG[priority], &identity, message);
    }
    Ok(())
}
pub fn syslog(c: &mut Call) -> Outcome {
    system(c, &format::variadic(c.host, c.registers, 2, c.x(1))?)
}
/// `__syslog_chk(priority, flags, format, ...)`
pub fn syslog_chk(c: &mut Call) -> Outcome {
    system(c, &format::variadic(c.host, c.registers, 3, c.x(2))?)
}
pub fn vsyslog(c: &mut Call) -> Outcome {
    system(c, &format::va_list(c.host, c.x(1), c.x(2))?)
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;

    #[test]
    fn records_and_failures() {
        let guest = Guest::new();
        let (tag, message) = (guest.data, guest.data + 512);
        guest.write(tag, b"tag\0");
        guest.write(message, b"%d apples\0");
        let count = || guest.runtime.log.count();
        assert_eq!(guest.call("__android_log_print", &[4, tag, message, 12]), 9);
        assert_eq!(guest.call("__android_log_write", &[4, tag, message]), 1);
        // The upper half of an int argument is not part of it.
        let high = 0xdead_0000_0000_0004;
        assert_eq!(
            guest.call("__android_log_buf_print", &[0, high, tag, message, 1]),
            8
        );
        assert_eq!(count(), 3);
        for bad in [[9, tag, message], [4, 0, message], [4, tag, 0], [4, 1, 1]] {
            assert!(guest.try_call("__android_log_write", &bad).is_err());
        }
        guest.write(tag, &[b'x'; 300]);
        assert!(guest
            .try_call("__android_log_write", &[4, tag, message])
            .is_err());
        let error = guest
            .try_call("__android_log_assert", &[0, 0, message, 3])
            .unwrap_err();
        assert!(error.ends_with("3 apples"), "{error}");
        assert_eq!(count(), 4);
    }
    #[test]
    fn syslog_mask() {
        let guest = Guest::new();
        guest.write(guest.data, b"x\0");
        let count = || guest.runtime.log.count();
        assert_eq!(guest.call("setlogmask", &[0]), 0xff);
        assert_eq!(guest.call("setlogmask", &[1 << 3]), 0xff);
        assert_eq!(guest.call("setlogmask", &[0]), 1 << 3);
        guest.call("syslog", &[3, guest.data]);
        guest.call("syslog", &[6, guest.data]);
        assert_eq!(count(), 1);
    }
}
