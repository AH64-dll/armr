//! Bounded, process-local Android NDK data parcels. No Binder objects, FDs,
//! kernel driver, cross-process transactions, identity or service provider.
#[path = "binder_status.rs"]
pub(crate) mod status;
#[path = "binder_values.rs"]
mod values;
use crate::call::{Call, Outcome};
use std::collections::BTreeMap;
use std::sync::Mutex;

const MAX_BYTES: usize = 1 << 20;
const MAX_LIVE: usize = 32;
const OK: i32 = 0;
const BAD: i32 = -22;
const OOM: i32 = -12;
const EOF: i32 = -61; // Android STATUS_NOT_ENOUGH_DATA = -ENODATA on this guest ABI.
#[derive(Default)]
struct Parcel {
    data: Vec<u8>,
    pos: usize,
}
impl Parcel {
    fn put(&mut self, b: &[u8]) -> i32 {
        let Some(end) = self.pos.checked_add(b.len()).filter(|n| *n <= MAX_BYTES) else {
            return OOM;
        };
        if end > self.data.len() {
            if self.data.try_reserve_exact(end - self.data.len()).is_err() {
                return OOM;
            }
            self.data.resize(end, 0);
        }
        self.data[self.pos..end].copy_from_slice(b);
        self.pos = end;
        OK
    }
    fn at(&self, start: usize, n: usize) -> Option<&[u8]> {
        self.data.get(start..start.checked_add(n)?)
    }
}
#[derive(Default)]
pub struct Parcels(Mutex<Registry>, status::Registry);
impl Parcels {
    pub(crate) fn shutdown(&self, host: &crate::Host) {
        self.1.shutdown(host);
    }
}
#[derive(Default)]
struct Registry {
    next: u64,
    live: BTreeMap<u64, Parcel>,
}
pub fn version(name: &[u8]) -> Option<&'static [u8]> {
    Some(match name {
        b"AParcel_marshal" | b"AParcel_unmarshal" => b"LIBBINDER_NDK33",
        b"AParcel_readBoolArray"
        | b"AParcel_writeBoolArray"
        | b"AParcel_readCharArray"
        | b"AParcel_writeCharArray"
        | b"AParcel_readString"
        | b"AParcel_readByteArray"
        | b"AParcel_readInt32Array"
        | b"AParcel_readUint32Array"
        | b"AParcel_readFloatArray"
        | b"AParcel_readInt64Array"
        | b"AParcel_readUint64Array"
        | b"AParcel_readDoubleArray"
        | b"AParcel_writeInt32Array"
        | b"AParcel_writeUint32Array"
        | b"AParcel_writeFloatArray"
        | b"AParcel_writeInt64Array"
        | b"AParcel_writeUint64Array"
        | b"AParcel_writeDoubleArray"
        | b"AParcel_readStatusHeader"
        | b"AParcel_writeStatusHeader"
        | b"AParcel_writeByteArray"
        | b"AParcel_writeString" => b"LIBBINDER_NDK",
        b"AParcel_create" | b"AParcel_getDataSize" | b"AParcel_appendFrom" => b"LIBBINDER_NDK31",
        b"AParcel_delete"
        | b"AParcel_setDataPosition"
        | b"AParcel_getDataPosition"
        | b"AParcel_writeInt32"
        | b"AParcel_writeUint32"
        | b"AParcel_writeInt64"
        | b"AParcel_writeUint64"
        | b"AParcel_writeByte"
        | b"AParcel_writeChar"
        | b"AParcel_writeBool"
        | b"AParcel_writeFloat"
        | b"AParcel_writeDouble"
        | b"AParcel_readInt32"
        | b"AParcel_readUint32"
        | b"AParcel_readInt64"
        | b"AParcel_readUint64"
        | b"AParcel_readByte"
        | b"AParcel_readChar"
        | b"AParcel_readBool"
        | b"AParcel_readFloat"
        | b"AParcel_readDouble" => b"LIBBINDER_NDK",
        _ => return status::version(name),
    })
}
fn scratch(n: usize) -> Result<Vec<u8>, i32> {
    if n > MAX_BYTES {
        return Err(OOM);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(n).map_err(|_| OOM)?;
    out.resize(n, 0);
    Ok(out)
}
fn padded(n: usize) -> Option<usize> {
    n.checked_add(3).map(|v| v & !3).filter(|&v| v <= MAX_BYTES)
}
fn write_string(c: &Call, p: &mut Parcel) -> i32 {
    let ptr = c.x(1);
    let len = c.x(2) as i32;
    if len < -1 || (len < 0 && ptr != 0) || (ptr == 0 && len != -1) {
        return BAD;
    }
    if len == -1 {
        return p.put(&(-1_i32).to_le_bytes());
    }
    let n = len as usize;
    if n > MAX_BYTES - 4 {
        return OOM;
    }
    let mut input = match scratch(n) {
        Ok(v) => v,
        Err(code) => return code,
    };
    if n > 0 && !c.host.read(ptr, &mut input) {
        return BAD;
    }
    {
        let Ok(utf8) = std::str::from_utf8(&input) else {
            return BAD;
        };
        let units = utf8.encode_utf16().count();
        let Some(extent) = (units + 1)
            .checked_mul(2)
            .and_then(padded)
            .and_then(|v| v.checked_add(4))
        else {
            return OOM;
        };
        let mut buf = match scratch(extent) {
            Ok(v) => v,
            Err(code) => return code,
        };
        buf[..4].copy_from_slice(&(units as i32).to_le_bytes());
        for (slot, unit) in buf[4..].chunks_exact_mut(2).zip(utf8.encode_utf16()) {
            slot.copy_from_slice(&unit.to_le_bytes());
        }
        p.put(&buf)
    }
}
pub fn run(c: &mut Call, name: &str) -> Outcome {
    if matches!(name, "AParcel_readBoolArray" | "AParcel_writeBoolArray") {
        let rc = values::packed_bools(c, name == "AParcel_readBoolArray");
        return c.ret_int(rc);
    }
    let key = c.x(0);
    if name == "AParcel_readString"
        || (name.starts_with("AParcel_read") && values::unit(name).is_some())
    {
        let result = values::read(
            c,
            values::unit(name).unwrap_or(1),
            name == "AParcel_readString",
        );
        return c.ret_int(result);
    }
    let mut regs = c
        .runtime
        .parcels
        .0
        .lock()
        .map_err(|_| "parcel table poisoned")?;
    match name {
        "AParcel_create" => {
            if regs.live.len() >= MAX_LIVE {
                return c.ret(0);
            }
            let id = regs
                .next
                .checked_add(1)
                .filter(|i| *i <= 0xffff_ffff)
                .ok_or("parcel tokens exhausted")?;
            regs.next = id;
            let id = 0x5043_0000_0000_0000 | id;
            regs.live.insert(id, Parcel::default());
            return c.ret(id);
        }
        "AParcel_delete" => {
            regs.live.remove(&key);
            return Ok(());
        }
        "AParcel_appendFrom" => {
            let to = c.x(1);
            let start = c.x(2) as i32;
            let length = c.x(3) as i32;
            let Some(src) = regs.live.get(&key) else {
                return c.ret_int(BAD);
            };
            let (Ok(start), Ok(length)) = (usize::try_from(start), usize::try_from(length)) else {
                return c.ret_int(BAD);
            };
            let Some(slice) = src.at(start, length) else {
                return c.ret_int(BAD);
            };
            if !regs.live.contains_key(&to) {
                return c.ret_int(BAD);
            }
            // Snapshot even when appending to self. No live reference into a
            // potentially reallocating destination survives the copy.
            let mut owned = Vec::new();
            if owned.try_reserve_exact(slice.len()).is_err() {
                return c.ret_int(OOM);
            }
            owned.extend_from_slice(slice);
            let result = regs
                .live
                .get_mut(&to)
                .expect("validated live destination")
                .put(&owned);
            return c.ret_int(result);
        }
        _ => {}
    }
    let Some(p) = regs.live.get_mut(&key) else {
        return c.ret_int(BAD);
    };
    if name.starts_with("AParcel_write") {
        if let Some(unit) = values::unit(name) {
            return c.ret_int(values::write(c, p, unit));
        }
    }
    match name {
        "AParcel_writeString" => {
            return c.ret_int(write_string(c, p));
        }
        "AParcel_marshal" => {
            let (Ok(start), Ok(n)) = (usize::try_from(c.x(2)), usize::try_from(c.x(3))) else {
                return c.ret_int(BAD);
            };
            let Some(bytes) = p.at(start, n) else {
                return c.ret_int(BAD);
            };
            if p.data.is_empty() {
                return c.ret_int(i32::MIN + 8);
            }
            if n != 0 && (c.x(1) == 0 || !c.host.write(c.x(1), bytes)) {
                return c.ret_int(BAD);
            }
            return c.ret_int(OK);
        }
        "AParcel_unmarshal" => {
            let Ok(n) = usize::try_from(c.x(2)) else {
                return c.ret_int(BAD);
            };
            let Some(extent) = padded(n) else {
                return c.ret_int(OOM);
            };
            let mut next = match scratch(extent) {
                Ok(v) => v,
                Err(code) => return c.ret_int(code),
            };
            if n != 0 && (c.x(1) == 0 || !c.host.read(c.x(1), &mut next[..n])) {
                return c.ret_int(BAD);
            }
            // The NDK replaces the data then performs a padded write from position
            // zero. Callers explicitly rewind before reading that payload.
            p.data = next;
            p.pos = extent;
            return c.ret_int(OK);
        }
        "AParcel_getDataSize" => return c.ret_int(p.data.len() as i32),
        "AParcel_getDataPosition" => return c.ret_int(p.pos as i32),
        "AParcel_setDataPosition" => {
            let Ok(pos) = usize::try_from(c.x(1) as i32) else {
                return c.ret_int(BAD);
            };
            // The NDK contract requires a previously valid position. No sparse
            // allocations or host address can be requested by seeking.
            if pos > p.data.len() {
                return c.ret_int(BAD);
            }
            p.pos = pos;
            return c.ret_int(OK);
        }
        _ => {}
    }
    if let Some(kind) = name.strip_prefix("AParcel_write") {
        let raw = match kind {
            "Float" => c.s(0).to_bits() as u64,
            "Double" => c.d(0).to_bits(),
            "Bool" => u64::from(c.x(1) as u8 != 0),
            "Byte" => i64::from(c.x(1) as i8) as u64,
            "Char" => u64::from(c.x(1) as u16),
            "Int32" | "Uint32" | "Int64" | "Uint64" => c.x(1),
            _ => return Err("unimplemented numeric parcel write".into()),
        };
        let wide = matches!(kind, "Int64" | "Uint64" | "Double");
        return c.ret_int(p.put(&raw.to_le_bytes()[..if wide { 8 } else { 4 }]));
    }
    if let Some(kind) = name.strip_prefix("AParcel_read") {
        let (slot, abi) = match kind {
            "Int64" | "Uint64" | "Double" => (8, 8),
            "Int32" | "Uint32" | "Float" => (4, 4),
            "Byte" | "Bool" => (4, 1),
            "Char" => (4, 2),
            _ => return Err("unimplemented numeric parcel read".into()),
        };
        let ptr = c.x(1);
        if ptr == 0 || !c.host.writable(ptr, abi) {
            return c.ret_int(BAD);
        }
        let Some(bytes) = p.at(p.pos, slot) else {
            return c.ret_int(EOF);
        };
        let ok = if kind == "Bool" {
            c.host
                .write(ptr, &[u8::from(bytes.iter().any(|&b| b != 0))])
        } else {
            c.host.write(ptr, &bytes[..abi])
        };
        if !ok {
            return c.ret_int(BAD);
        }
        p.pos += slot;
        return c.ret_int(OK);
    }
    Err("unrecognized parcel operation".into())
}
