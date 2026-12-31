//! Android NDK contiguous arrays and UTF-8 string allocators. All addresses
//! are in the guest. Never hold the parcel registry mutex across guest code.
use super::{padded, scratch, Parcel, BAD, EOF, MAX_BYTES, OK, OOM};
use crate::{Call, Host};
const UNEXPECTED_NULL: i32 = i32::MIN + 8;
struct Slot<'a>(&'a Host, u64);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.release(self.1);
    }
}
thread_local! {static ALLOC_DEPTH:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};}
struct Depth;
impl Depth {
    fn enter() -> Result<Self, i32> {
        ALLOC_DEPTH.with(|d| {
            if d.get() >= 8 {
                Err(OOM)
            } else {
                d.set(d.get() + 1);
                Ok(Self)
            }
        })
    }
}
impl Drop for Depth {
    fn drop(&mut self) {
        ALLOC_DEPTH.with(|d| d.set(d.get() - 1));
    }
}
fn alloc(c: &Call, len: i32, string: bool) -> Result<u64, i32> {
    let _depth = Depth::enter()?;
    let callback = c.x(2);
    if callback == 0 {
        return Err(BAD);
    }
    let slot = if string && len < 0 {
        None
    } else {
        Some(Slot(c.host, c.host.allocate(8, true).ok_or(OOM)?))
    };
    let addr = slot.as_ref().map_or(0, |x| x.1);
    let accepted = c
        .host
        .executor()
        .and_then(|mut ex| ex.invoke3(callback, c.x(1), u64::from(len as u32), addr))
        .map_err(|_| BAD)?;
    if accepted as u8 == 0 {
        return Err(if len < 0 { UNEXPECTED_NULL } else { OOM });
    }
    if len <= 0 {
        return Ok(0);
    }
    let mut bytes = [0; 8];
    if !c.host.read(addr, &mut bytes) {
        return Err(BAD);
    }
    let dest = u64::from_le_bytes(bytes);
    if dest == 0 {
        return Err(OOM);
    }
    Ok(dest)
}
fn take_len(p: &mut Parcel) -> Result<i32, i32> {
    let data = p.at(p.pos, 4).ok_or(EOF)?;
    let len = i32::from_le_bytes(data.try_into().map_err(|_| BAD)?);
    p.pos += 4;
    Ok(len)
}
pub(super) fn read(c: &Call, unit: usize, string: bool) -> i32 {
    let key = c.x(0);
    // String16 is read in its entirety *before* the NDK allocator. For a
    // primitive vector Android reads just its count before calling it.
    let (n, encoded) = {
        let Ok(mut regs) = c.runtime.parcels.0.lock() else {
            return BAD;
        };
        let Some(p) = regs.live.get_mut(&key) else {
            return BAD;
        };
        let n = match take_len(p) {
            Ok(n) => n,
            Err(rc) => return rc,
        };
        if n < -1 {
            return BAD;
        }
        if string && n >= 0 {
            let Some(bytes) = (n as usize)
                .checked_add(1)
                .and_then(|v| v.checked_mul(2))
                .and_then(padded)
            else {
                return OOM;
            };
            let Some(slice) = p.at(p.pos, bytes) else {
                return EOF;
            };
            if slice[n as usize * 2..n as usize * 2 + 2] != [0, 0] {
                return BAD;
            }
            let mut text = Vec::new();
            let Some(max) = (n as usize)
                .checked_mul(3)
                .and_then(|v| v.checked_add(1))
                .filter(|v| *v <= MAX_BYTES * 2)
            else {
                return OOM;
            };
            if text.try_reserve(max).is_err() {
                return OOM;
            }
            let words = slice[..n as usize * 2]
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]));
            for ch in char::decode_utf16(words) {
                let Ok(ch) = ch else {
                    return BAD;
                };
                let mut temp = [0; 4];
                text.extend_from_slice(ch.encode_utf8(&mut temp).as_bytes());
            }
            text.push(0);
            p.pos += bytes;
            (text.len() as i32, Some(text))
        } else {
            if !string && n > 0 && n as usize > p.data.len() - p.pos {
                return OOM;
            }
            (n, None)
        }
    };
    let dest = match alloc(c, n, string) {
        Ok(ptr) => ptr,
        Err(rc) => return rc,
    };
    if n <= 0 {
        return OK;
    }
    if let Some(bytes) = encoded {
        return if c.host.write(dest, &bytes) { OK } else { BAD };
    }
    let len = match (n as usize).checked_mul(unit) {
        Some(v) => v,
        None => return OOM,
    };
    let wire_len = if unit == 2 {
        match len.checked_mul(2) {
            Some(v) => v,
            None => return OOM,
        }
    } else {
        len
    };
    let Some(extent) = padded(wire_len) else {
        return OOM;
    };
    let Ok(mut reg) = c.runtime.parcels.0.lock() else {
        return BAD;
    };
    let Some(p) = reg.live.get_mut(&key) else {
        return BAD;
    };
    let Some(bytes) = p.at(p.pos, extent) else {
        return OOM;
    };
    if unit == 2 {
        let mut chars = match scratch(len) {
            Ok(v) => v,
            Err(rc) => return rc,
        };
        for (a, b) in bytes.chunks_exact(4).zip(chars.chunks_exact_mut(2)) {
            b.copy_from_slice(&a[..2]);
        }
        if !c.host.write(dest, &chars) {
            return BAD;
        }
    } else if !c.host.write(dest, &bytes[..len]) {
        return BAD;
    }
    p.pos += extent;
    OK
}
pub(super) fn write(c: &Call, p: &mut Parcel, unit: usize) -> i32 {
    let (src, n) = (c.x(1), c.x(2) as i32);
    if n < -1 || (n < 0 && src != 0) || (n > 0 && src == 0) {
        return BAD;
    }
    if n <= 0 {
        return p.put(&n.to_le_bytes());
    }
    let Some(len) = (n as usize).checked_mul(unit) else {
        return OOM;
    };
    let wire_len = if unit == 2 {
        match len.checked_mul(2) {
            Some(v) => v,
            None => return OOM,
        }
    } else {
        len
    };
    let Some(total) = padded(wire_len)
        .and_then(|v| v.checked_add(4))
        .filter(|v| *v <= MAX_BYTES)
    else {
        return OOM;
    };
    let mut data = match scratch(total) {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    data[..4].copy_from_slice(&n.to_le_bytes());
    if unit == 2 {
        let mut chars = match scratch(len) {
            Ok(v) => v,
            Err(rc) => return rc,
        };
        if !c.host.read(src, &mut chars) {
            return BAD;
        }
        for (a, b) in chars.chunks_exact(2).zip(data[4..].chunks_exact_mut(4)) {
            b[..2].copy_from_slice(a);
        }
    } else if !c.host.read(src, &mut data[4..4 + len]) {
        return BAD;
    }
    p.put(&data)
}
pub(super) fn unit(name: &str) -> Option<usize> {
    let ty = name
        .strip_prefix("AParcel_read")
        .or_else(|| name.strip_prefix("AParcel_write"))?
        .strip_suffix("Array")?;
    match ty {
        "Byte" => Some(1),
        "Char" => Some(2),
        "Int32" | "Uint32" | "Float" => Some(4),
        "Int64" | "Uint64" | "Double" => Some(8),
        _ => None,
    }
}

// The Android std::vector<bool> allocator is not contiguous. The NDK
// calls the app's getter/setter for each boolean, encoded as an int32.
pub(super) fn packed_bools(c: &Call, read: bool) -> i32 {
    let _depth = match Depth::enter() {
        Ok(d) => d,
        Err(rc) => return rc,
    };
    let (key, ctx, method) = (c.x(0), c.x(1), c.x(3));
    let n = {
        let Ok(mut g) = c.runtime.parcels.0.lock() else {
            return BAD;
        };
        let Some(p) = g.live.get_mut(&key) else {
            return BAD;
        };
        let n = if read {
            match take_len(p) {
                Ok(v) => v,
                Err(rc) => return rc,
            }
        } else {
            c.x(2) as i32
        };
        if n < -1 {
            return BAD;
        }
        if n > 8192 {
            return OOM;
        }
        if n > 0 && method == 0 {
            return BAD;
        }
        if read {
            if n > 0 && n as usize > p.data.len() - p.pos {
                return OOM;
            }
        } else if p.put(&n.to_le_bytes()) != OK {
            return OOM;
        }
        n
    };
    if !read && n <= 0 {
        return OK;
    }
    let mut ex = match c.host.executor() {
        Ok(v) => v,
        Err(_) => return BAD,
    };
    if read {
        if c.x(2) == 0 {
            return BAD;
        }
        match ex.invoke(c.x(2), ctx, u64::from(n as u32)) {
            Ok(v) if v as u8 != 0 => (),
            Ok(_) => return if n < 0 { UNEXPECTED_NULL } else { OOM },
            Err(_) => return BAD,
        }
    }
    for i in 0..n {
        if read {
            let val = {
                let Ok(mut g) = c.runtime.parcels.0.lock() else {
                    return BAD;
                };
                let Some(p) = g.live.get_mut(&key) else {
                    return BAD;
                };
                match take_len(p) {
                    Ok(v) => u64::from(v != 0),
                    Err(rc) => return rc,
                }
            };
            if ex.invoke3(method, ctx, i as u64, val).is_err() {
                return BAD;
            }
        } else {
            let val = match ex.invoke(method, ctx, i as u64) {
                Ok(v) => i32::from(v as u8 != 0),
                Err(_) => return BAD,
            };
            let Ok(mut g) = c.runtime.parcels.0.lock() else {
                return BAD;
            };
            let Some(p) = g.live.get_mut(&key) else {
                return BAD;
            };
            let rc = p.put(&val.to_le_bytes());
            if rc != OK {
                return rc;
            }
        }
    }
    OK
}
