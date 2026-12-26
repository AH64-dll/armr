//! `mem*`, `str*` and `wcs*`. Bulk copies stay with the C++ address space,
//! which knows the fast paths into the guest heap.
use crate::call::{size, Call, Outcome, Reader, Stop};
use crate::Host;
use std::cmp::Ordering;

/// Longest string `strcmp` walks before giving up on a terminator.
const COMPARE: u64 = 1 << 20;

fn failed(c: &Call, name: &str) {
    crate::log(&format!(
        "ISOMR_{name}_FAIL dst={:x} arg={:x} n={:x} lr={:x}",
        c.x(0),
        c.x(1),
        c.x(2),
        c.registers.saved[11]
    ));
}
/// Tolerates a bad range: the games' copy loops check no status, and failing
/// the call would end the whole guest over one bad copy.
pub fn memcpy(c: &mut Call) -> Outcome {
    let done = size(c.x(2)).is_ok_and(|n| n == 0 || c.host.copy(c.x(0), c.x(1), n));
    if !done || (c.x(1) == 0 && c.x(2) != 0) {
        failed(c, "MEMCPY");
    }
    Ok(())
}
pub fn memmove(c: &mut Call) -> Outcome {
    let count = size(c.x(2))?;
    if count == 0 || c.host.copy(c.x(0), c.x(1), count) {
        Ok(())
    } else {
        Err("guest memory copy touches an invalid range".into())
    }
}
pub fn memcpy_chk(c: &mut Call) -> Outcome {
    if c.x(2) > c.x(3) {
        return Err("fortified memcpy destination bound exceeded".into());
    }
    memmove(c)
}
pub fn memset(c: &mut Call) -> Outcome {
    let count = size(c.x(2))?;
    if count == 0 || c.host.fill(c.x(0), c.x(1) as u8, count) {
        Ok(())
    } else {
        failed(c, "MEMSET");
        Err("guest memory fill touches an invalid range".into())
    }
}
fn order(c: &mut Call, order: Ordering) -> Outcome {
    c.ret_int(order as i32)
}
pub fn memcmp(c: &mut Call) -> Outcome {
    let (left, right, count) = (c.x(0), c.x(1), size(c.x(2))?);
    let (mut a, mut b) = ([0; 4096], [0; 4096]);
    let mut offset = 0;
    while offset < count {
        let amount = (count - offset).min(a.len());
        let (a, b) = (&mut a[..amount], &mut b[..amount]);
        let at = offset as u64;
        if !c.host.read(left.wrapping_add(at), a) || !c.host.read(right.wrapping_add(at), b) {
            return Err("guest memory compare touches an invalid range".into());
        }
        // Byte slices compare like memcmp.
        if a != b {
            return order(c, (*a).cmp(b));
        }
        offset += amount;
    }
    c.ret(0)
}
/// Address of the first `value` in `count` bytes, reading no further than
/// the piece that holds it.
fn find(host: &Host, address: u64, value: u8, count: usize) -> Result<Option<u64>, String> {
    let mut buffer = [0; 4096];
    let mut offset = 0;
    while offset < count {
        let piece = &mut buffer[..(count - offset).min(4096)];
        let at = address.wrapping_add(offset as u64);
        if !host.read(at, piece) {
            return Err("guest byte search touches an invalid range".into());
        }
        if let Some(index) = piece.iter().position(|&b| b == value) {
            return Ok(Some(at + index as u64));
        }
        offset += piece.len();
    }
    Ok(None)
}
pub fn memchr(c: &mut Call) -> Outcome {
    let found = find(c.host, c.x(0), c.x(1) as u8, size(c.x(2))?)?;
    c.ret(found.unwrap_or(0))
}
pub fn wmemchr(c: &mut Call) -> Outcome {
    let (source, target) = (c.x(0), c.x(1) as u32);
    for index in 0..c.x(2) {
        let at = index
            .checked_mul(4)
            .and_then(|offset| source.checked_add(offset))
            .ok_or("guest wide-character search address overflowed")?;
        match c.host.read_u32(at) {
            Some(value) if value == target => return c.ret(at),
            Some(_) => {}
            None => return Err("guest wide-character search touches an invalid range".into()),
        }
    }
    c.ret(0)
}
pub fn strlen(c: &mut Call) -> Outcome {
    let length = c.host.tolerant_length(c.x(0)).inspect_err(|_| {
        failed(c, "STRLEN");
    })?;
    c.ret(length)
}
/// Length up to `bound`; unlike `strlen`, a pointer whose first byte is
/// unreadable is an error.
fn bounded_length(c: &Call, address: u64, bound: u64) -> Result<u64, String> {
    if address == 0 {
        return Ok(0);
    }
    match c.host.string_length(address, bound) {
        (0, Stop::Unreadable) => Err("guest bounded string touches an invalid range".into()),
        (length, _) => Ok(length),
    }
}
pub fn strnlen(c: &mut Call) -> Outcome {
    let length = bounded_length(c, c.x(0), c.x(1))?;
    c.ret(length)
}
pub fn strlen_chk(c: &mut Call) -> Outcome {
    let length = bounded_length(c, c.x(0), c.x(1))?;
    if length == c.x(1) {
        return Err("fortified strlen source bound exceeded".into());
    }
    c.ret(length)
}
/// The string at `address` with its terminator.
fn whole(c: &Call, address: u64) -> Result<Vec<u8>, String> {
    let length = c.host.tolerant_length(address)?;
    c.host.bytes(address, length + 1)
}
/// The readable part of the string at `address`, without terminator.
fn body(c: &Call, address: u64) -> Result<Vec<u8>, String> {
    let length = c.host.tolerant_length(address)?;
    c.host.bytes(address, length)
}
pub fn strchr(c: &mut Call) -> Outcome {
    let length = c.host.tolerant_length(c.x(0))?;
    let found = find(c.host, c.x(0), c.x(1) as u8, size(length + 1)?)?;
    c.ret(found.unwrap_or(0))
}
pub fn strrchr(c: &mut Call) -> Outcome {
    let target = c.x(1) as u8;
    let found = whole(c, c.x(0))?.iter().rposition(|&b| b == target);
    let result = found.map_or(0, |index| c.x(0) + index as u64);
    c.ret(result)
}
fn members(c: &Call, address: u64) -> Result<[bool; 256], String> {
    let mut set = [false; 256];
    for byte in body(c, address)? {
        set[usize::from(byte)] = true;
    }
    Ok(set)
}
/// Rejects a pointer that is not readable at all, which the tolerant length
/// would take for an empty string.
fn probe(c: &Call, address: u64) -> Result<(), String> {
    if c.host.read(address, &mut [0]) {
        Ok(())
    } else {
        Err("guest string is unreadable or unterminated".into())
    }
}
pub fn strspn(c: &mut Call) -> Outcome {
    probe(c, c.x(0))?;
    probe(c, c.x(1))?;
    let (text, set) = (body(c, c.x(0))?, members(c, c.x(1))?);
    let end = text.iter().position(|&b| !set[usize::from(b)]);
    c.ret(end.unwrap_or(text.len()) as u64)
}
pub fn strcspn(c: &mut Call) -> Outcome {
    let (text, set) = (body(c, c.x(0))?, members(c, c.x(1))?);
    let end = text.iter().position(|&b| set[usize::from(b)]);
    c.ret(end.unwrap_or(text.len()) as u64)
}
pub fn strpbrk(c: &mut Call) -> Outcome {
    let (text, set) = (body(c, c.x(0))?, members(c, c.x(1))?);
    let found = text.iter().position(|&b| set[usize::from(b)]);
    let result = found.map_or(0, |index| c.x(0) + index as u64);
    c.ret(result)
}
pub fn strstr(c: &mut Call) -> Outcome {
    let (text, needle) = (body(c, c.x(0))?, body(c, c.x(1))?);
    if needle.is_empty() {
        return Ok(());
    }
    let found = text.windows(needle.len()).position(|w| w == needle);
    let result = found.map_or(0, |index| c.x(0) + index as u64);
    c.ret(result)
}
/// Compares at most `limit` bytes. None: no terminator within the limit.
fn compare(c: &Call, limit: u64) -> Result<Option<Ordering>, String> {
    let mut left = Reader::new(c.host, c.x(0));
    let mut right = Reader::new(c.host, c.x(1));
    for _ in 0..limit {
        let (Some(a), Some(b)) = (left.byte(), right.byte()) else {
            return Err("guest string compare touches an invalid range".into());
        };
        if a != b || a == 0 {
            return Ok(Some(a.cmp(&b)));
        }
    }
    Ok(None)
}
pub fn strcmp(c: &mut Call) -> Outcome {
    match compare(c, COMPARE)? {
        Some(result) => order(c, result),
        None => Err("guest string compare exceeds its length bound".into()),
    }
}
pub fn strncmp(c: &mut Call) -> Outcome {
    // Any larger count is a promise that the strings end before it.
    let limit = c.x(2).min(COMPARE);
    match compare(c, limit)? {
        Some(result) => order(c, result),
        None if limit == c.x(2) => c.ret(0),
        None => Err("guest string compare exceeds its length bound".into()),
    }
}
pub fn strcasecmp(c: &mut Call) -> Outcome {
    probe(c, c.x(0))?;
    probe(c, c.x(1))?;
    let mut left = whole(c, c.x(0))?;
    let mut right = whole(c, c.x(1))?;
    left.make_ascii_lowercase();
    right.make_ascii_lowercase();
    order(c, left.cmp(&right))
}
fn put(c: &Call, to: u64, bytes: &[u8], name: &str) -> Outcome {
    if to != 0 && c.host.write(to, bytes) {
        Ok(())
    } else {
        Err(format!("guest {name} destination is not writable"))
    }
}
pub fn strcpy(c: &mut Call) -> Outcome {
    let text = whole(c, c.x(1))?;
    put(c, c.x(0), &text, "strcpy")
}
/// `__strcpy_chk(dst, src, dst_size)`.
pub fn strcpy_chk(c: &mut Call) -> Outcome {
    let text = whole(c, c.x(1))?;
    if text.len() as u64 > c.x(2) {
        return Err("guest __strcpy_chk source is too long".into());
    }
    put(c, c.x(0), &text, "__strcpy_chk")
}
fn append(c: &mut Call, text: &[u8], name: &str) -> Outcome {
    let length = c.host.tolerant_length(c.x(0))?;
    put(c, c.x(0) + length, text, name)
}
pub fn strcat(c: &mut Call) -> Outcome {
    let text = whole(c, c.x(1))?;
    append(c, &text, "strcat")
}
/// The first `count` bytes of a string that may be unterminated beyond them.
fn prefix(c: &Call, address: u64, count: u64) -> Result<Vec<u8>, String> {
    if address == 0 {
        return Err("guest string pointer is null".into());
    }
    let (length, _) = c.host.string_length(address, count);
    c.host.bytes(address, length)
}
pub fn strncat(c: &mut Call) -> Outcome {
    let mut text = prefix(c, c.x(1), c.x(2))?;
    text.push(0);
    append(c, &text, "strncat")
}
/// Pads with zeros to the count, and as on Android leaves no terminator when
/// the source fills it.
pub fn strncpy(c: &mut Call) -> Outcome {
    let count = size(c.x(2))?;
    if count == 0 {
        return Ok(());
    }
    let mut text = prefix(c, c.x(1), count as u64)?;
    text.resize(count, 0);
    put(c, c.x(0), &text, "strncpy")
}
pub fn strlcpy(c: &mut Call) -> Outcome {
    let mut text = body(c, c.x(1))?;
    let length = text.len() as u64;
    if c.x(2) != 0 {
        text.truncate((c.x(2) - 1).min(length) as usize);
        text.push(0);
        put(c, c.x(0), &text, "strlcpy")?;
    }
    c.ret(length)
}
pub fn strlcat(c: &mut Call) -> Outcome {
    let mut text = body(c, c.x(1))?;
    let length = text.len() as u64;
    let present = bounded_length(c, c.x(0), c.x(2))?;
    if present < c.x(2) {
        text.truncate((c.x(2) - present - 1).min(length) as usize);
        text.push(0);
        put(c, c.x(0) + present, &text, "strlcat")?;
    }
    c.ret(present + length)
}
pub fn strdup(c: &mut Call) -> Outcome {
    let text = whole(c, c.x(0))?;
    let copy = c
        .host
        .allocate(text.len() as u64, true)
        .ok_or("guest strdup allocation failed")?;
    if !c.host.write(copy, &text) {
        c.host.release(copy);
        return Err("guest strdup allocation failed".into());
    }
    c.ret(copy)
}
/// Characters before the terminator, and whether there was one.
fn wide(host: &Host, address: u64) -> (Vec<u32>, bool) {
    let mut text = Vec::new();
    let mut reader = Reader::new(host, address);
    while text.len() < COMPARE as usize {
        let mut bytes = [0; 4];
        for byte in &mut bytes {
            let Some(next) = reader.byte() else {
                return (text, false);
            };
            *byte = next;
        }
        match u32::from_le_bytes(bytes) {
            0 => return (text, true),
            character => text.push(character),
        }
    }
    (text, false)
}
/// Compares what is readable; a string that runs into unreadable memory
/// sorts after one that ended properly at the same place.
pub fn wcscmp(c: &mut Call) -> Outcome {
    let (left, left_ended) = wide(c.host, c.x(0));
    let (right, right_ended) = wide(c.host, c.x(1));
    let common = left.len().min(right.len());
    let result = left[..common]
        .cmp(&right[..common])
        .then(right_ended.cmp(&left_ended))
        .then(left.len().cmp(&right.len()));
    order(c, result)
}
pub fn wcslen(c: &mut Call) -> Outcome {
    match wide(c.host, c.x(0)) {
        (text, true) => c.ret(text.len() as u64),
        _ => Err("guest wcslen source is not readable".into()),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::{Guest, Rng};
    use std::ffi::{c_char, c_int};
    extern "C" {
        fn strcmp(a: *const c_char, b: *const c_char) -> c_int;
        fn strncmp(a: *const c_char, b: *const c_char, n: usize) -> c_int;
        fn strspn(a: *const c_char, b: *const c_char) -> usize;
        fn strcspn(a: *const c_char, b: *const c_char) -> usize;
        fn strstr(a: *const c_char, b: *const c_char) -> *const c_char;
        fn strchr(a: *const c_char, b: c_int) -> *const c_char;
        fn strrchr(a: *const c_char, b: c_int) -> *const c_char;
        fn strpbrk(a: *const c_char, b: *const c_char) -> *const c_char;
        fn strncpy(to: *mut c_char, from: *const c_char, n: usize) -> *mut c_char;
    }
    #[test]
    fn agrees_with_the_c_library() {
        let guest = Guest::new();
        let mut rng = Rng(3);
        let (a, b, out) = (guest.data + 4090, guest.data + 1, guest.data + 8000);
        for _ in 0..20_000 {
            let mut make = |limit| {
                let mut text: Vec<u8> = (0..rng.below(limit))
                    .map(|_| b"abcA\xe9"[rng.below(5) as usize])
                    .collect();
                text.push(0);
                text
            };
            let (left, right) = (make(20), make(5));
            guest.write(a, &left);
            guest.write(b, &right);
            let (l, r) = (left.as_ptr().cast(), right.as_ptr().cast());
            let n = rng.below(8);
            let c = b"abz\0"[rng.below(4) as usize];
            let offset = |found: *const c_char| {
                if found.is_null() {
                    0
                } else {
                    a + (found as usize - l as usize) as u64
                }
            };
            let int = |name, args: &[u64]| guest.call(name, args) as i32;
            // SAFETY: both strings are terminated; `raw` holds 8 bytes.
            unsafe {
                assert_eq!(int("strcmp", &[a, b]), strcmp(l, r).signum());
                assert_eq!(
                    int("strncmp", &[a, b, n]),
                    strncmp(l, r, n as usize).signum()
                );
                assert_eq!(guest.call("strspn", &[a, b]), strspn(l, r) as u64);
                assert_eq!(guest.call("strcspn", &[a, b]), strcspn(l, r) as u64);
                assert_eq!(guest.call("strstr", &[a, b]), offset(strstr(l, r)));
                assert_eq!(guest.call("strpbrk", &[a, b]), offset(strpbrk(l, r)));
                assert_eq!(
                    guest.call("strchr", &[a, c.into()]),
                    offset(strchr(l, c.into()))
                );
                assert_eq!(
                    guest.call("strrchr", &[a, c.into()]),
                    offset(strrchr(l, c.into()))
                );
                let mut raw = [0x55u8; 8];
                strncpy(raw.as_mut_ptr().cast(), l, n as usize);
                guest.write(out, &[0x55; 8]);
                assert_eq!(guest.call("strncpy", &[out, a, n]), out);
                assert_eq!(guest.bytes(out, 8), raw);
            }
        }
    }
    #[test]
    fn strings_at_the_end_of_readable_memory() {
        let guest = Guest::new();
        let end = guest.data + guest.size as u64;
        guest.write(end - 5, b"hello");
        // Tolerated: the readable part counts.
        assert_eq!(guest.call("strlen", &[end - 5]), 5);
        assert_eq!(guest.call("strnlen", &[end - 5, 3]), 3);
        assert_eq!(guest.call("strncpy", &[guest.data, end - 5, 5]), guest.data);
        for (name, args) in [
            ("strcpy", vec![guest.data, end - 5]),
            ("strlen", vec![0]),
            ("strspn", vec![end, end - 5]),
            ("strcmp", vec![end - 5, end - 5]),
            ("__strlen_chk", vec![end - 5, 5]),
            ("wcslen", vec![end - 4]),
            ("memchr", vec![end - 5, 0, 6]),
        ] {
            assert!(guest.try_call(name, &args).is_err(), "{name}");
        }
    }
    #[test]
    fn bounded_copies() {
        let guest = Guest::new();
        let (d, s) = (guest.data, guest.data + 64);
        guest.write(s, b"abcdef\0");
        guest.write(d, b"xy\0.......");
        assert_eq!(guest.call("strlcat", &[d, s, 6]), 8);
        assert_eq!(guest.bytes(d, 7), b"xyabc\0.");
        assert_eq!(guest.call("strlcpy", &[d, s, 3]), 6);
        assert_eq!(guest.bytes(d, 4), b"ab\0b");
        guest.call("strncat", &[d, s, 2]);
        assert_eq!(guest.bytes(d, 5), b"abab\0");
        assert!(guest.try_call("__strcpy_chk", &[d, s, 6]).is_err());
        assert_eq!(guest.call("__strcpy_chk", &[d, s, 7]), d);
        assert!(guest.try_call("__memcpy_chk", &[d, s, 8, 7]).is_err());
        let copy = guest.call("strdup", &[s]);
        assert_eq!(guest.bytes(copy, 7), b"abcdef\0");
        // Overlapping moves and a memcpy from nowhere, which gives zeros.
        guest.call("memmove", &[s + 1, s, 6]);
        assert_eq!(guest.bytes(s, 7), b"aabcdef");
        assert_eq!(guest.call("memcpy", &[s, 0, 2]), s);
        assert_eq!(guest.bytes(s, 3), b"\0\0b");
    }
}
