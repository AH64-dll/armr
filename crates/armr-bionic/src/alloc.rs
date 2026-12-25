//! Guest allocator imports use the Rust checked heap and authoritative map.
//! Never substitute a host heap pointer or silently ignore an invalid free.
use crate::{DispatchError, Errno, Return};
use armr_memory::{heap::GuestHeap, AddressSpace, Fault};
pub(crate) const NAMES: &[&str] = &[
    "malloc",
    "calloc",
    "realloc",
    "memalign",
    "aligned_alloc",
    "posix_memalign",
    "free",
];
fn errno(f: Fault) -> Option<Errno> {
    match f {
        Fault::Overflow | Fault::Limit | Fault::Exhausted => Some(Errno(12)),
        Fault::Invalid => Some(Errno::INVAL),
        _ => None,
    }
}
pub(crate) fn invoke(
    heap: &mut GuestHeap,
    name: &str,
    a: [u64; 6],
    map: &mut AddressSpace,
) -> Result<Return, DispatchError> {
    let normal = |x0| Return {
        x0,
        set_errno: None,
    };
    let fail = |e| Return {
        x0: 0,
        set_errno: Some(e),
    };
    let valid_align = |n: u64| n >= 8 && n.is_power_of_two();
    if name == "posix_memalign" {
        if !valid_align(a[1]) {
            return Ok(normal(22));
        }
        if a[0] == 0 || map.check_write(a[0], 8).is_err() {
            return Err(DispatchError::GuestMemory(Errno::FAULT));
        }
        let addr = match heap.aligned(map, a[2], a[1]) {
            Ok(p) => p,
            Err(f) => {
                return errno(f)
                    .map(|e| normal(e.0 as u64))
                    .ok_or(DispatchError::HeapFault(f))
            }
        };
        if let Err(e) = map.write(a[0], &addr.to_le_bytes()) {
            heap.free(map, addr).map_err(DispatchError::HeapFault)?;
            return Err(DispatchError::HeapFault(e));
        }
        return Ok(normal(0));
    }
    if name == "free" {
        if a[0] != 0 {
            heap.free(map, a[0]).map_err(DispatchError::HeapFault)?;
        }
        return Ok(normal(0));
    }
    if matches!(name, "memalign" | "aligned_alloc")
        && (!valid_align(a[0]) || name == "aligned_alloc" && a[1] % a[0] != 0)
    {
        return Ok(fail(Errno::INVAL));
    }
    let result = match name {
        "malloc" => heap.malloc(map, a[0]),
        "calloc" => heap.calloc(map, a[0], a[1]),
        "realloc" => heap.realloc(map, a[0], a[1]),
        "memalign" | "aligned_alloc" => heap.aligned(map, a[1], a[0]),
        _ => unreachable!(),
    };
    match result {
        Ok(p) => Ok(normal(p)),
        Err(f) => {
            // An invalid existing allocation is not a mere allocation failure.
            if name == "realloc"
                && matches!(
                    f,
                    Fault::Invalid | Fault::Overlap | Fault::Unmapped | Fault::Denied
                )
            {
                return Err(DispatchError::HeapFault(f));
            }
            errno(f).map(fail).ok_or(DispatchError::HeapFault(f))
        }
    }
}
