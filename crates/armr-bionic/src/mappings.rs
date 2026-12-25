//! Bounded guest anonymous and authorized private-snapshot mappings.
//! Never host executable allocations or MAP_SHARED impersonation.
use crate::{Errno, Return};
use armr_memory::{
    pages::{AnonymousMappings, FileGrant},
    AddressSpace, Fault,
};
const PAGE: u64 = 4096;
const MAX_SNAPSHOT: u64 = 64 * 1024 * 1024;
pub(crate) const NAMES: &[&str] = &["mmap", "mmap64", "munmap", "mprotect", "madvise"];
fn errno(f: Fault) -> Errno {
    match f {
        Fault::Denied => Errno::ACCES,
        Fault::Invalid | Fault::Overflow => Errno::INVAL,
        Fault::Limit | Fault::Exhausted | Fault::Unmapped | Fault::Overlap => Errno(12),
    }
}
pub(crate) fn is_private_file(name: &str, a: [u64; 6]) -> bool {
    matches!(name, "mmap" | "mmap64") && a[3] as u32 == 2
}
/// Retain one session staging reservation until the bytes are installed or
/// dropped. Concurrent guest threads cannot each reserve a 64 MiB buffer.
pub(crate) struct Snapshot<'a> {
    pub(crate) bytes: Result<Vec<u8>, Errno>,
    pub(crate) _reservation: std::sync::MutexGuard<'a, ()>,
}
/// Prepare file-backed mappings before acquiring the guest memory broker's
/// write view. Limit staging even if the session has a large VA arena.
pub(crate) fn private_snapshot<C: crate::ClockSource>(
    services: &crate::Services<C>,
    a: [u64; 6],
    capacity: usize,
) -> Result<Vec<u8>, Errno> {
    let prot = a[2] as u32;
    if prot > 7 || a[1] == 0 || a[5] % PAGE != 0 || a[5] > i64::MAX as u64 {
        return Err(Errno::INVAL);
    }
    // A readable descriptor is data authority only, not guest code authority.
    if prot & 4 != 0 {
        return Err(Errno::ACCES);
    }
    let rounded = a[1].checked_add(PAGE - 1).ok_or(Errno::OVERFLOW)? & !(PAGE - 1);
    if rounded > MAX_SNAPSHOT || rounded > capacity as u64 {
        return Err(Errno(12));
    }
    // Retain the exact open-file description at this call boundary. Closing
    // or recycling its descriptor concurrently cannot redirect this read.
    let description = services
        .fds
        .lock()
        .map_err(|_| Errno::IO)?
        .get(a[4] as i32)?;
    let file = description.lock().map_err(|_| Errno::IO)?;
    file.snapshot(a[5], rounded, &services.stop)
}
pub(crate) fn call(
    maps: &mut AnonymousMappings,
    mem: &mut AddressSpace,
    name: &str,
    a: [u64; 6],
    snapshot: Option<Result<&[u8], Errno>>,
) -> Return {
    let result = match name {
        "mmap" | "mmap64" => {
            match a[3] as u32 {
                0x22 => {
                    if a[4] as i32 != -1 || a[5] != 0 {
                        Err(Errno::INVAL)
                    } else {
                        maps.map(mem, a[0], a[1], a[2] as u32).map_err(errno)
                    }
                }
                2 => snapshot.unwrap_or(Err(Errno::IO)).and_then(|bytes| {
                    // The host service stages the aligned offset window only.
                    // This slice's byte 0 represents the already-checked file offset.
                    maps.map_private_file(
                        mem,
                        a[0],
                        a[1],
                        a[2] as u32,
                        FileGrant {
                            bytes,
                            offset: 0,
                            allow_execute: false,
                        },
                    )
                    .map_err(errno)
                }),
                // No fixed-address overwrite, MAP_SHARED coherence/writeback,
                // automatic grow-down stack, or other flags are emulated here.
                _ => Err(Errno::NOTSUP),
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
