//! API-29 AIDL result objects. An AStatus is data, not a Binder endpoint.
use crate::{call::Stop, Call, Host, Outcome};
use std::{collections::BTreeMap, sync::Mutex};

const SERVICE: i32 = -8;
const TRANSACTION: i32 = -129;
const UNKNOWN: i32 = i32::MIN;
const FAILED: i32 = UNKNOWN + 2;
const MAX_MESSAGE: usize = 4096;
const MAX_LIVE: usize = 128;

#[derive(Default)]
pub(super) struct Registry(Mutex<Entries>);
#[derive(Default)]
struct Entries {
    values: BTreeMap<u64, Value>,
    sequence: u32,
    stopped: bool,
}
struct Value {
    bytes: Vec<u8>,
    exception: i32,
    detail: i32,
    // Guest-owned view allocated by the runtime. Never a host pointer.
    message: u64,
}
impl Registry {
    pub(super) fn shutdown(&self, host: &Host) {
        let mut table = self.0.lock().unwrap_or_else(|e| e.into_inner());
        table.stopped = true;
        for (_, entry) in std::mem::take(&mut table.values) {
            host.release(entry.message);
        }
    }
}
fn exception(n: i32) -> i32 {
    if (-9..=0).contains(&n) || n == TRANSACTION {
        n
    } else {
        TRANSACTION
    }
}
fn transaction(n: i32) -> i32 {
    // Public Android ARM64 binder_status_t values (bionic errno numbers).
    match n {
        0 | -12 | -38 | -22 | -2 | -1 | -19 | -17 | -32 | -75 | -61 | -11 | -110 | -74 => n,
        x if [UNKNOWN, UNKNOWN + 1, FAILED, UNKNOWN + 7, UNKNOWN + 8].contains(&x) => n,
        _ => UNKNOWN,
    }
}
fn guest_text(host: &Host, ptr: Option<u64>) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(addr) = ptr {
        let (length, stop) = host.string_length(addr, (MAX_MESSAGE + 1) as u64);
        if stop != Stop::Terminator {
            return None;
        }
        bytes.try_reserve_exact(length as usize + 1).ok()?;
        bytes.resize(length as usize, 0);
        if !bytes.is_empty() && !host.read(addr, &mut bytes) {
            return None;
        }
    }
    Some(bytes)
}
impl Entries {
    fn add(&mut self, host: &Host, kind: i32, detail: i32, mut bytes: Vec<u8>) -> Option<u64> {
        if self.stopped || self.values.len() >= MAX_LIVE || bytes.len() > MAX_MESSAGE {
            return None;
        }
        let seq = self.sequence.checked_add(1)?;
        bytes.push(0);
        let result = host.allocate(bytes.len() as u64, false)?;
        if !host.write(result, &bytes) {
            host.release(result);
            return None;
        }
        bytes.pop();
        self.sequence = seq;
        let token = 0x5354_0000_0000_0000 | u64::from(seq);
        self.values.insert(
            token,
            Value {
                exception: kind,
                detail,
                message: result,
                bytes,
            },
        );
        Some(token)
    }
}
pub(super) fn version(n: &[u8]) -> Option<&'static [u8]> {
    match n {
        b"AStatus_newOk"
        | b"AStatus_fromExceptionCode"
        | b"AStatus_fromExceptionCodeWithMessage"
        | b"AStatus_fromServiceSpecificError"
        | b"AStatus_fromServiceSpecificErrorWithMessage"
        | b"AStatus_fromStatus"
        | b"AStatus_isOk"
        | b"AStatus_getExceptionCode"
        | b"AStatus_getServiceSpecificError"
        | b"AStatus_getStatus"
        | b"AStatus_getMessage"
        | b"AStatus_delete" => Some(b"LIBBINDER_NDK"),
        _ => None,
    }
}
pub(crate) fn run(c: &mut Call, op: &str) -> Outcome {
    let key = c.x(0);
    let n = key as i32;
    let mut regs = c
        .runtime
        .parcels
        .1
         .0
        .lock()
        .map_err(|_| "Binder status registry unavailable")?;
    let (kind, detail, ptr) = match op {
        "AStatus_newOk" => (0, 0, None),
        "AStatus_fromExceptionCode" | "AStatus_fromExceptionCodeWithMessage" => {
            let code = exception(n);
            (
                code,
                if code == TRANSACTION { FAILED } else { 0 },
                op.ends_with("WithMessage").then(|| c.x(1)),
            )
        }
        "AStatus_fromServiceSpecificError" | "AStatus_fromServiceSpecificErrorWithMessage" => {
            (SERVICE, n, op.ends_with("WithMessage").then(|| c.x(1)))
        }
        "AStatus_fromStatus" => {
            let status = transaction(n);
            (if status == 0 { 0 } else { TRANSACTION }, status, None)
        }
        "AStatus_delete" => {
            if let Some(v) = regs.values.remove(&key) {
                c.host.release(v.message);
            }
            return Ok(());
        }
        _ => {
            let v = regs
                .values
                .get(&key)
                .ok_or("invalid or retired Android Binder status object")?;
            return match op {
                "AStatus_isOk" => c.ret((v.exception == 0).into()),
                "AStatus_getExceptionCode" => c.ret_int(v.exception),
                "AStatus_getServiceSpecificError" => {
                    c.ret_int(if v.exception == SERVICE { v.detail } else { 0 })
                }
                "AStatus_getStatus" => c.ret_int(if v.exception == TRANSACTION {
                    v.detail
                } else {
                    0
                }),
                "AStatus_getMessage" => c.ret(v.message),
                _ => Err("unknown Android Binder status operation".into()),
            };
        }
    };
    let Some(bytes) = guest_text(c.host, ptr) else {
        return c.ret(0);
    };
    c.ret(regs.add(c.host, kind, detail, bytes).unwrap_or(0))
}

fn push32(w: &mut Vec<u8>, v: i32) {
    w.extend_from_slice(&v.to_le_bytes())
}
impl Value {
    fn encode(&self) -> Result<Vec<u8>, i32> {
        if self.exception == TRANSACTION {
            return Err(self.detail);
        }
        let mut wire = Vec::new();
        push32(&mut wire, self.exception);
        if self.exception != 0 {
            let utf = std::str::from_utf8(&self.bytes).map_err(|_| super::BAD)?;
            push32(&mut wire, utf.encode_utf16().count() as i32);
            for ch in utf.encode_utf16().chain([0]) {
                wire.extend_from_slice(&ch.to_le_bytes());
            }
            wire.resize((wire.len() + 3) & !3, 0);
            push32(&mut wire, 0); // no remote stack trace
            if self.exception == SERVICE {
                push32(&mut wire, self.detail);
            }
            if self.exception == -9 {
                push32(&mut wire, 0);
            } // no flattened Parcelable payload
        }
        Ok(wire)
    }
}
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], i32> {
        let end = self.pos.checked_add(count).ok_or(super::BAD)?;
        let bytes = self.data.get(self.pos..end).ok_or(super::EOF)?;
        self.pos = end;
        Ok(bytes)
    }
    fn num(&mut self) -> Result<i32, i32> {
        Ok(i32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| super::EOF)?,
        ))
    }
    fn sized_block(&mut self) -> Result<(), i32> {
        let n = self.num()?;
        if n == 0 {
            return Ok(());
        }
        if n < 4 || n % 4 != 0 {
            return Err(super::BAD);
        }
        self.take((n - 4) as usize)?;
        Ok(())
    }
    fn value(&mut self) -> Result<(i32, i32, Vec<u8>), i32> {
        let kind = self.num()?;
        if kind == 0 {
            return Ok((0, 0, vec![]));
        }
        // No RPC/Java-only app-ops reply headers or Binder handles are accepted.
        if !(-9..=-1).contains(&kind) {
            return Err(super::BAD);
        }
        let n = self.num()?;
        let text = if n == -1 {
            Vec::new()
        } else {
            let n = usize::try_from(n)
                .ok()
                .filter(|n| *n <= MAX_MESSAGE)
                .ok_or(super::BAD)?;
            let count = (n + 1) * 2;
            let raw = self.take((count + 3) & !3)?;
            if raw[count - 2..count] != [0, 0] {
                return Err(super::BAD);
            }
            let chars = raw[..count - 2]
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]));
            let mut s = String::new();
            for c in char::decode_utf16(chars) {
                s.push(c.map_err(|_| super::BAD)?);
                if s.len() > MAX_MESSAGE {
                    return Err(super::BAD);
                }
            }
            s.into_bytes()
        };
        self.sized_block()?;
        let detail = if kind == SERVICE { self.num()? } else { 0 };
        if kind == -9 {
            self.sized_block()?;
        }
        Ok((kind, detail, text))
    }
}
pub(crate) fn header(c: &mut Call, write: bool) -> Outcome {
    let mut parcels = c
        .runtime
        .parcels
        .0
        .lock()
        .map_err(|_| "Android parcel table unavailable")?;
    let Some(p) = parcels.live.get_mut(&c.x(0)) else {
        return c.ret_int(super::BAD);
    };
    let mut statuses = c
        .runtime
        .parcels
        .1
         .0
        .lock()
        .map_err(|_| "Binder status table unavailable")?;
    if write {
        let Some(v) = statuses.values.get(&c.x(1)) else {
            return c.ret_int(super::BAD);
        };
        return c.ret_int(match v.encode() {
            Ok(w) => p.put(&w),
            Err(code) => code,
        });
    }
    let out = c.x(1);
    if !c.host.writable(out, 8) {
        return c.ret_int(super::BAD);
    }
    let mut reader = Reader {
        data: &p.data,
        pos: p.pos,
    };
    let (kind, detail, msg) = match reader.value() {
        Ok(v) => v,
        Err(code) => return c.ret_int(code),
    };
    let Some(token) = statuses.add(c.host, kind, detail, msg) else {
        return c.ret_int(super::OOM);
    };
    if !c.host.write(out, &token.to_le_bytes()) {
        if let Some(v) = statuses.values.remove(&token) {
            c.host.release(v.message);
        }
        return c.ret_int(super::BAD);
    }
    p.pos = reader.pos;
    c.ret_int(super::OK)
}
