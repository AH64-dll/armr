//! Locale objects, multibyte conversion and character classes. Every locale
//! a guest creates behaves as `C.UTF-8`, the only one Android's libc has.
use crate::call::{Call, Outcome};
use crate::Host;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

const ALL_CATEGORIES: u64 = 8127;
const GLOBAL: u64 = u64::MAX;
const NAME: usize = 128;
const FAULT: i32 = 14;
const NO_MEMORY: i32 = 12;
const INVALID: i32 = 22;
const ILLEGAL_SEQUENCE: i32 = 84;

#[derive(Default)]
struct State {
    locales: HashSet<u64>,
    selected: HashMap<u32, u64>,
    name: Vec<u8>,
    name_buffer: Option<u64>,
    conventions: Option<u64>,
}
#[derive(Default)]
pub struct Locales(Mutex<State>);

impl Locales {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn contains(&self, locale: u64) -> bool {
        self.state().locales.contains(&locale)
    }
    pub fn count(&self) -> usize {
        self.state().locales.len()
    }
    pub fn shutdown(&self, host: &Host) -> Outcome {
        let mut state = self.state();
        state.selected.clear();
        let mut owned: Vec<u64> = state.locales.drain().collect();
        owned.extend(state.name_buffer.take());
        owned.extend(state.conventions.take());
        let failed = owned.iter().filter(|a| !host.release(**a)).count();
        if failed > 0 {
            return Err(format!("{failed} guest locale allocations did not release"));
        }
        Ok(())
    }
}
fn errno(c: &mut Call, value: i32, result: u64) -> Outcome {
    c.host.set_errno(value);
    c.ret(result)
}
/// `newlocale(mask, name, base)`.
pub fn newlocale(c: &mut Call) -> Outcome {
    let (mask, base) = (c.x(0), c.x(2));
    if mask == 0 || mask & !ALL_CATEGORIES != 0 {
        return errno(c, INVALID, 0);
    }
    if c.x(1) == 0 || !c.host.read(c.x(1), &mut [0]) {
        return errno(c, FAULT, 0);
    }
    if c.host
        .string(c.x(1), NAME as u64)
        .is_none_or(|n| n.is_empty())
    {
        return errno(c, INVALID, 0);
    }
    let mut state = c.runtime.locales.state();
    if base != 0 && base != GLOBAL && !state.locales.contains(&base) {
        drop(state);
        return errno(c, INVALID, 0);
    }
    let Some(locale) = c.host.allocate(16, true) else {
        drop(state);
        return errno(c, NO_MEMORY, 0);
    };
    let marker = [0x4953_4f4d_524c_4f43u64.to_le_bytes(), mask.to_le_bytes()].concat();
    if !c.host.write(locale, &marker) {
        c.host.release(locale);
        return Err("guest locale allocation is unwritable".into());
    }
    state.locales.insert(locale);
    drop(state);
    c.ret(locale)
}
pub fn freelocale(c: &mut Call) -> Outcome {
    let locale = c.x(0);
    let mut state = c.runtime.locales.state();
    if !state.locales.contains(&locale) {
        return Err("guest locale handle is invalid".into());
    }
    if state.selected.values().any(|&s| s == locale) {
        return Err("guest locale handle is still selected".into());
    }
    if !c.host.release(locale) {
        return Err("guest locale allocation did not release".into());
    }
    state.locales.remove(&locale);
    drop(state);
    c.ret(0)
}
pub fn uselocale(c: &mut Call) -> Outcome {
    let locale = c.x(0);
    let thread = c
        .host
        .thread_id()
        .ok_or("current guest thread has no locale state")?;
    let mut state = c.runtime.locales.state();
    let previous = state.selected.get(&thread).copied().unwrap_or(GLOBAL);
    match locale {
        0 => {}
        GLOBAL => {
            state.selected.remove(&thread);
        }
        _ if state.locales.contains(&locale) => {
            state.selected.insert(thread, locale);
        }
        _ => {
            drop(state);
            return errno(c, INVALID, 0);
        }
    }
    drop(state);
    c.ret(previous)
}
/// `setlocale(category, name)`: accepts and reports back any name, because
/// guests treat a refusal as a fatal set-up error.
pub fn setlocale(c: &mut Call) -> Outcome {
    let mut state = c.runtime.locales.state();
    if c.x(1) != 0 {
        let Some(name) = c.host.string(c.x(1), NAME as u64) else {
            drop(state);
            return errno(c, FAULT, 0);
        };
        state.name = name;
    }
    let buffer = match state.name_buffer {
        Some(buffer) => buffer,
        None => {
            let Some(buffer) = c.host.allocate(NAME as u64, true) else {
                drop(state);
                return errno(c, NO_MEMORY, 0);
            };
            *state.name_buffer.insert(buffer)
        }
    };
    let mut image = if state.name.is_empty() {
        b"C.UTF-8".to_vec()
    } else {
        state.name.clone()
    };
    image.resize(NAME, 0);
    if !c.host.write(buffer, &image) {
        return Err("setlocale buffer is unwritable".into());
    }
    drop(state);
    c.ret(buffer)
}
/// The C locale's `struct lconv`: ten string pointers, then 14 `char`s that
/// are CHAR_MAX ("not available"). It lives until the process ends.
pub fn localeconv(c: &mut Call) -> Outcome {
    let mut state = c.runtime.locales.state();
    let block = match state.conventions {
        Some(block) => block,
        None => {
            const STRINGS: u64 = 96;
            let block = c
                .host
                .allocate(STRINGS + 3, true)
                .ok_or("localeconv allocation failed")?;
            let mut image = (block + STRINGS).to_le_bytes().to_vec();
            for _ in 1..10 {
                image.extend_from_slice(&(block + STRINGS + 1).to_le_bytes());
            }
            // Android's `char` is unsigned on ARM64.
            image.resize(94, 0xff);
            image.resize(STRINGS as usize, 0);
            image.extend_from_slice(b".\0\0");
            if !c.host.write(block, &image) {
                c.host.release(block);
                return Err("localeconv write failed".into());
            }
            *state.conventions.insert(block)
        }
    };
    drop(state);
    c.ret(block)
}
pub fn mb_cur_max(c: &mut Call) -> Outcome {
    c.ret(4)
}

/// One UTF-8 character; None when `bytes` starts with anything else.
fn decode(bytes: &[u8]) -> Option<(char, usize)> {
    let length = match bytes.first()? {
        0..=0x7f => 1,
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return None,
    };
    let text = std::str::from_utf8(bytes.get(..length)?).ok()?;
    Some((text.chars().next()?, length))
}
/// `mbtowc(wchar_t *out, const char *in, size_t available)`.
pub fn mbtowc(c: &mut Call) -> Outcome {
    let (out, source, available) = (c.x(0), c.x(1), c.x(2));
    if source == 0 {
        return c.ret(0);
    }
    if available == 0 {
        return errno(c, ILLEGAL_SEQUENCE, u64::MAX);
    }
    let mut bytes = [0; 4];
    if !c.host.read(source, &mut bytes[..1]) {
        return errno(c, FAULT, u64::MAX);
    }
    let length = match bytes[0] {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 1,
    };
    if available < length as u64 {
        return errno(c, ILLEGAL_SEQUENCE, u64::MAX);
    }
    if !c.host.read(source, &mut bytes[..length]) {
        return errno(c, FAULT, u64::MAX);
    }
    let Some((character, used)) = decode(&bytes[..length]) else {
        return errno(c, ILLEGAL_SEQUENCE, u64::MAX);
    };
    if out != 0 && !c.host.write_u32(out, character.into()) {
        return errno(c, FAULT, u64::MAX);
    }
    c.ret(if character == '\0' { 0 } else { used as u64 })
}
/// `wcrtomb(char *out, wchar_t character, mbstate_t *state)`.
pub fn wcrtomb(c: &mut Call) -> Outcome {
    let (out, state) = (c.x(0), c.x(2));
    if state != 0 && !c.host.write_u32(state, 0) {
        return errno(c, FAULT, u64::MAX);
    }
    if out == 0 {
        return c.ret(1);
    }
    let Some(character) = char::from_u32(c.x(1) as u32) else {
        return errno(c, ILLEGAL_SEQUENCE, u64::MAX);
    };
    let mut bytes = [0; 4];
    let bytes = character.encode_utf8(&mut bytes).as_bytes();
    if !c.host.write(out, bytes) {
        return errno(c, FAULT, u64::MAX);
    }
    c.ret(bytes.len() as u64)
}
/// Converts up to `limit` characters into `out` (any number, for measuring,
/// when `out` is null). `position` is where a restartable call keeps its
/// source pointer.
fn convert(c: &mut Call, source: u64, position: Option<u64>) -> Outcome {
    let (out, limit) = (c.x(0), c.x(2));
    if source == 0 {
        return Err("multibyte conversion source is null".into());
    }
    let mut reader = crate::call::Reader::new(c.host, source);
    let (mut at, mut wide) = (source, Vec::new());
    let mut written = 0;
    let mut next = None;
    while out == 0 || written < limit {
        let first = reader
            .byte()
            .ok_or("multibyte conversion source is not readable")?;
        let mut bytes = vec![first];
        let decoded = loop {
            match decode(&bytes) {
                Some(found) => break Some(found),
                None if first >= 0xc2 && bytes.len() < 4 => match reader.byte() {
                    Some(byte @ 0x80..=0xbf) => bytes.push(byte),
                    _ => break None,
                },
                None => break None,
            }
        };
        let Some((character, length)) = decoded else {
            return errno(c, ILLEGAL_SEQUENCE, u64::MAX);
        };
        if out != 0 {
            wide.extend_from_slice(&u32::from(character).to_le_bytes());
        }
        if character == '\0' {
            next = Some(0);
            break;
        }
        at += length as u64;
        written += 1;
    }
    if out != 0 {
        if !c.host.write(out, &wide) {
            return errno(c, FAULT, u64::MAX);
        }
        if let Some(position) = position {
            c.host.write_u64(position, next.unwrap_or(at));
        }
    }
    c.ret(written)
}
pub fn mbstowcs(c: &mut Call) -> Outcome {
    convert(c, c.x(1), None)
}
pub fn mbsrtowcs(c: &mut Call) -> Outcome {
    let source = c
        .host
        .read_u64(c.x(1))
        .ok_or("mbsrtowcs *src is not readable")?;
    convert(c, source, Some(c.x(1)))
}

/// An `isalpha`-style test. Values outside ASCII, EOF included, are in no
/// class of the C locale.
pub fn class(c: &mut Call, test: fn(u8) -> bool) -> Outcome {
    let value = c.x(0) as u32;
    c.ret(u64::from(value < 128 && test(value as u8)))
}
pub fn toupper(c: &mut Call) -> Outcome {
    let value = c.x(0) as u32;
    c.ret_int(match u8::try_from(value) {
        Ok(byte) => byte.to_ascii_uppercase().into(),
        Err(_) => value as i32,
    })
}
pub fn tolower(c: &mut Call) -> Outcome {
    let value = c.x(0) as u32;
    c.ret_int(match u8::try_from(value) {
        Ok(byte) => byte.to_ascii_lowercase().into(),
        Err(_) => value as i32,
    })
}
/// An `iswalpha`-style test; Android classifies all of Unicode.
pub fn wide_class(c: &mut Call, test: fn(char) -> bool) -> Outcome {
    let found = char::from_u32(c.x(0) as u32).is_some_and(test);
    c.ret(found.into())
}
pub fn printable(c: char) -> bool {
    !c.is_control()
}
pub fn graphic(c: char) -> bool {
    printable(c) && !c.is_whitespace()
}
pub fn punctuation(c: char) -> bool {
    graphic(c) && !c.is_alphanumeric()
}
fn mapped(c: &mut Call, mut to: impl Iterator<Item = char>, from: u32) -> Outcome {
    // A mapping to several characters has no single-character form.
    let result = match (to.next(), to.next()) {
        (Some(single), None) => single.into(),
        _ => from,
    };
    c.ret(result.into())
}
pub fn towupper(c: &mut Call) -> Outcome {
    let value = c.x(0) as u32;
    match char::from_u32(value) {
        Some(character) => mapped(c, character.to_uppercase(), value),
        None => c.ret(value.into()),
    }
}
pub fn towlower(c: &mut Call) -> Outcome {
    let value = c.x(0) as u32;
    match char::from_u32(value) {
        Some(character) => mapped(c, character.to_lowercase(), value),
        None => c.ret(value.into()),
    }
}
pub fn toascii(c: &mut Call) -> Outcome {
    c.ret(c.x(0) & 0x7f)
}
/// The single byte of a character, or EOF.
pub fn wctob(c: &mut Call) -> Outcome {
    let value = c.x(0) as u32;
    c.ret_int(if value < 128 { value as i32 } else { -1 })
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;
    #[test]
    fn locale_objects() {
        let g = Guest::new();
        g.write(g.data, b"en_US.UTF-8\0");
        assert_eq!(g.call("newlocale", &[0, g.data, 0]), 0);
        assert_eq!(g.errno(), 22);
        let locale = g.call("newlocale", &[8127, g.data, 0]);
        assert_ne!(locale, 0);
        assert_eq!(g.call("uselocale", &[locale]), u64::MAX);
        assert_eq!(g.call("uselocale", &[0]), locale);
        assert!(g.try_call("freelocale", &[locale]).is_err());
        assert_eq!(g.call("uselocale", &[u64::MAX]), locale);
        g.write(g.data + 64, b"12\0");
        assert_eq!(g.call("strtoll_l", &[g.data + 64, 0, 10, locale]), 12);
        g.call("freelocale", &[locale]);
        assert_eq!(g.call("strtoll_l", &[g.data + 64, 0, 10, locale]), 0);
        let name = g.call("setlocale", &[0, 0]);
        assert_eq!(g.bytes(name, 8), b"C.UTF-8\0");
        assert_eq!(g.call("setlocale", &[0, g.data]), name);
        assert_eq!(g.bytes(name, 6), b"en_US.");
        let conventions = g.call("localeconv", &[]);
        let point = u64::from_le_bytes(g.bytes(conventions, 8).try_into().unwrap());
        assert_eq!(g.bytes(point, 2), b".\0");
        assert_eq!(g.bytes(conventions + 80, 14), [0xff; 14]);
        g.runtime.locales.shutdown(&g.runtime.host).unwrap();
        assert_eq!(g.live_allocations(), 0);
    }
    #[test]
    fn multibyte() {
        let g = Guest::new();
        let (text, out, position) = (g.data, g.data + 256, g.data + 512);
        g.write(text, "aé€😀\0".as_bytes());
        g.write(position, &text.to_le_bytes());
        assert_eq!(g.call("mbstowcs", &[0, text, 0]), 4);
        assert_eq!(g.call("mbsrtowcs", &[out, position, 3, 0]), 3);
        assert_eq!(g.bytes(position, 8), (text + 6).to_le_bytes());
        assert_eq!(g.call("mbsrtowcs", &[out, position, 9, 0]), 1);
        assert_eq!(g.bytes(out, 4), 0x1f600u32.to_le_bytes());
        assert_eq!(g.bytes(position, 8), [0; 8]);
        assert_eq!(g.call("mbtowc", &[out, text + 1, 1]), u64::MAX);
        assert_eq!(g.errno(), 84);
        assert_eq!(g.call("mbtowc", &[out, text + 1, 2]), 2);
        // Overlong, surrogate and stray bytes.
        for bad in [
            &[0xc0, 0x80, 0][..],
            &[0xed, 0xa0, 0x80, 0],
            &[0x80, 0],
            &[0xe2, 0x82, 0],
        ] {
            g.write(text, bad);
            assert_eq!(g.call("mbstowcs", &[0, text, 0]), u64::MAX, "{bad:x?}");
        }
        assert_eq!(g.call("wcrtomb", &[out, 0x20ac, 0]), 3);
        assert_eq!(g.bytes(out, 3), "€".as_bytes());
        assert_eq!(g.call("wcrtomb", &[out, 0xd800, 0]), u64::MAX);
    }
    #[test]
    fn classes_match_the_c_library() {
        extern "C" {
            fn isalpha(c: i32) -> i32;
            fn isdigit(c: i32) -> i32;
            fn isspace(c: i32) -> i32;
            fn isalnum(c: i32) -> i32;
            fn isupper(c: i32) -> i32;
            fn islower(c: i32) -> i32;
            fn ispunct(c: i32) -> i32;
            fn isxdigit(c: i32) -> i32;
            fn isprint(c: i32) -> i32;
            fn iscntrl(c: i32) -> i32;
            fn isgraph(c: i32) -> i32;
            fn toupper(c: i32) -> i32;
            fn tolower(c: i32) -> i32;
        }
        let g = Guest::new();
        type Test = unsafe extern "C" fn(i32) -> i32;
        let tests: [(&str, Test); 11] = [
            ("isalpha", isalpha),
            ("isdigit", isdigit),
            ("isspace", isspace),
            ("isalnum", isalnum),
            ("isupper", isupper),
            ("islower", islower),
            ("ispunct", ispunct),
            ("isxdigit", isxdigit),
            ("isprint", isprint),
            ("iscntrl", iscntrl),
            ("isgraph", isgraph),
        ];
        for value in -1..256i32 {
            let argument = [i64::from(value) as u64];
            // SAFETY: EOF and unsigned char values are the valid arguments.
            unsafe {
                for (name, test) in tests {
                    assert_eq!(
                        g.call(name, &argument) != 0,
                        test(value) != 0,
                        "{name} {value}"
                    );
                    if (0..128).contains(&value) {
                        let wide = name.replacen("is", "isw", 1);
                        assert_eq!(
                            g.call(&wide, &argument) != 0,
                            test(value) != 0,
                            "{wide} {value}"
                        );
                    }
                }
                assert_eq!(g.call("toupper", &argument) as i32, toupper(value));
                assert_eq!(g.call("tolower", &argument) as i32, tolower(value));
            }
        }
        assert_eq!(g.call("towupper", &[0xe9]), 0xc9);
        assert_eq!(g.call("towupper", &[0xdf]), 0xdf);
        assert_eq!(g.call("iswalpha", &[0x434]), 1);
    }
}
