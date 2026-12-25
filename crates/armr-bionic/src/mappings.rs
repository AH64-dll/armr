//! Bounded guest anonymous mapping imports, never host executable allocations.
use crate::{Errno, Return};
use armr_memory::{pages::AnonymousMappings, AddressSpace, Fault};
pub(crate) const NAMES: &[&str] = &["mmap", "mmap64", "munmap", "mprotect", "madvise"];
fn errno(f: Fault) -> Errno {
    match f {
        Fault::Denied => Errno::ACCES,
        Fault::Invalid | Fault::Overflow => Errno::INVAL,
        Fault::Limit | Fault::Exhausted | Fault::Unmapped | Fault::Overlap => Errno(12),
    }
}
pub(crate) fn call(
    maps: &mut AnonymousMappings,
    mem: &mut AddressSpace,
    name: &str,
    a: [u64; 6],
) -> Return {
    let result = match name {
        "mmap" | "mmap64" => {
            // Exactly private anonymous, no fixed-address overwrite, MAP_SHARED,
            // fd backing or automatic grow-down stack semantics.
            if a[3] as u32 != 0x22 {
                Err(Errno::NOTSUP)
            } else if a[4] as i32 != -1 || a[5] != 0 {
                Err(Errno::INVAL)
            } else {
                maps.map(mem, a[0], a[1], a[2] as u32).map_err(errno)
            }
        }
        "munmap" => maps.unmap(mem, a[0], a[1]).map(|()| 0).map_err(errno),
        "mprotect" => maps
            .protect(mem, a[0], a[1], a[2] as u32)
            .map(|()| 0)
            .map_err(errno),
        "madvise" => match a[2] as i32 {
            0 => maps.advise(mem, a[0], a[1], false),
            4 => maps.advise(mem, a[0], a[1], true),
            _ => return Return::from_libc(Err(Errno::NOTSUP)),
        }
        .map(|()| 0)
        .map_err(errno),
        _ => unreachable!(),
    };
    Return::from_libc(result)
}
