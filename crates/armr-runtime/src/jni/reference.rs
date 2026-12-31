//! Guest-visible compatibility objects. Keep the class and payload inside
//! the same guest allocation, with a 64-byte header and C terminators.
use crate::heap::{Heap, Kind, WritePolicy};
const MAGIC: u32 = 0x4b4c4a4f;
const HEADER: usize = 64;
const CLASS: &[u8] = b"java/lang/Class";
pub fn normalize(name: &str) -> &str {
    name.strip_prefix('L')
        .and_then(|s| s.strip_suffix(';'))
        .unwrap_or(name)
}
pub fn matches(a: &str, b: &str) -> bool {
    let slash = |c| if c == b'.' { b'/' } else { c };
    normalize(a)
        .bytes()
        .map(slash)
        .eq(normalize(b).bytes().map(slash))
}
pub fn assignable(source: &str, target: &str) -> bool {
    super::hierarchy::assignable(source, target).unwrap_or(false)
}
pub fn allocate(heap: &Heap, kind: u32, ty: &str, value: &[u8]) -> Option<u64> {
    let ty = normalize(ty).as_bytes();
    let (class, payload) = match kind {
        0 => (CLASS, Some(ty)),
        1 => (ty, None),
        2 => (b"java/lang/String".as_slice(), Some(value)),
        _ => return None,
    };
    let start = HEADER.checked_add(class.len())?.checked_add(1)?;
    let total = start.checked_add(payload.map_or(0, |p| p.len() + 1))?;
    let mut data = vec![0; total];
    data[..4].copy_from_slice(&MAGIC.to_le_bytes());
    data[4..8].copy_from_slice(&1u32.to_le_bytes());
    data[HEADER..start - 1].copy_from_slice(class);
    if let Some(p) = payload {
        data[start..total - 1].copy_from_slice(p);
    }
    let addr = heap.write().alloc(total as u64, 16, Kind::Zero, 0);
    if addr == 0 {
        return None;
    }
    let payload_addr = if payload.is_some() {
        addr + start as u64
    } else {
        addr
    };
    data[8..16].copy_from_slice(&(addr + HEADER as u64).to_le_bytes());
    data[16..24].copy_from_slice(&payload_addr.to_le_bytes());
    data[56..64].copy_from_slice(&addr.to_le_bytes());
    if heap.store(addr, &data, None, WritePolicy::Checked, None, None) == 0 {
        let _ = heap.write().release(addr, false);
        return None;
    }
    Some(addr)
}
/// Publish a freshly allocated compatibility object to the current local frame.
pub(super) fn local_object(
    store: &mut super::payload::Store,
    locals: &mut super::locals::Locals,
    heap: &Heap,
    thread: u64,
    method: u64,
    ty: &str,
) -> Option<u64> {
    if thread == 0 {
        return None;
    }
    let h = allocate(heap, 1, ty, &[])?;
    let entry = super::handles::Entry {
        identity: h,
        backend: 0,
        payload: super::payload::Payload {
            method,
            name: ty.as_bytes().into(),
        },
    };
    if store
        .put(super::handles::LOCAL_OBJECT, h, entry, &[])
        .is_none()
    {
        let _ = heap.write().release(h, false);
        return None;
    }
    locals.track(thread, h);
    Some(h)
}
pub fn recover(heap: &Heap, addr: u64) -> Option<String> {
    let state = heap.read();
    let read = |a, n: &mut [u8]| {
        let span = state.span(a, n.len())?;
        (state.access(&span, false) && state.arena.read(span.start, n)).then_some(())
    };
    let mut header = [0; HEADER];
    read(addr, &mut header)?;
    let pointer = |i: usize| u64::from_le_bytes(header[i..i + 8].try_into().unwrap());
    let class_addr = addr.checked_add(HEADER as u64)?;
    let payload_addr = class_addr.checked_add((CLASS.len() + 1) as u64)?;
    if header[..4] != MAGIC.to_le_bytes()
        || pointer(8) != class_addr
        || pointer(16) != payload_addr
        || pointer(56) != addr
    {
        return None;
    }
    let mut class = [0; CLASS.len() + 1];
    read(class_addr, &mut class)?;
    if &class[..CLASS.len()] != CLASS || class[CLASS.len()] != 0 {
        return None;
    }
    let mut bytes = Vec::new();
    for i in 0..256 {
        let mut byte = [0];
        read(payload_addr.checked_add(i)?, &mut byte)?;
        if byte[0] == 0 {
            let name = std::str::from_utf8(&bytes).ok()?;
            if name.is_empty() {
                return None;
            }
            return Some(if name.starts_with('[') {
                name.to_owned()
            } else {
                format!("L{name};")
            });
        }
        bytes.push(byte[0]);
    }
    None
}
#[test]
fn recovery_checks_inline_pointers_and_terminators() {
    let heap = Heap::new(0x10000, 8192, [0; 3]).unwrap();
    for name in ["Ljava/lang/Class;", "[I", "LLabel;"] {
        let reference = allocate(&heap, 0, name, &[]).unwrap();
        assert_eq!(recover(&heap, reference).as_deref(), Some(name));
        heap.store(
            reference + 16,
            &0u64.to_le_bytes(),
            None,
            WritePolicy::Checked,
            None,
            None,
        );
        assert_eq!(recover(&heap, reference), None);
    }
    assert_eq!(recover(&heap, u64::MAX), None);
    assert!(matches("Ljava.lang.Class;", "java/lang/Class"));
    assert!(assignable("[I", "java/lang/Cloneable"));
}
