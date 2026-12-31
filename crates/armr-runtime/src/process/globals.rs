//! Process-owned Android LP64 exported data objects, not host C object widths.
use crate::{heap::Kind, Host, Outcome};
const BYTES: usize = 0x400;
const ENVIRON: u64 = 0x10;
const EMPTY_VECTOR: u64 = 0x100;
const EMPTY_STRING: u64 = 0x110;
// Android long/pointers are 64-bit even on a Windows LLP64 host.
const SYMBOLS: [(&str, u64); 14] = [
    ("__stack_chk_guard", 0x00),
    ("environ", ENVIRON),
    ("tzname", 0x20),
    ("timezone", 0x30),
    ("daylight", 0x40),
    ("optarg", 0x50),
    ("optind", 0x60),
    ("opterr", 0x70),
    ("optopt", 0x80),
    ("__progname", 0x90),
    ("program_invocation_name", 0xa0),
    ("program_invocation_short_name", 0xb0),
    ("in6addr_any", 0xc0),
    ("in6addr_loopback", 0xd0),
];
pub(super) struct Globals {
    base: u64,
    pinned: bool,
}
impl Globals {
    pub(super) fn name(index: usize) -> Option<&'static str> {
        SYMBOLS.get(index).map(|&(name, _)| name)
    }
    pub(super) fn address(&self, index: usize) -> u64 {
        self.base + SYMBOLS[index].1
    }
    pub(super) fn empty_environment(&self) -> u64 {
        self.base + EMPTY_VECTOR
    }
    pub(super) fn environ_address(&self) -> u64 {
        self.base + ENVIRON
    }
    pub(super) fn create(h: &Host) -> Result<Self, String> {
        let guard = h
            .threads()
            .ok_or("guest process stack guard unavailable")?
            .initialize_guard()?;
        // Production static guest storage cannot be freed by guest free().
        // A standalone embedding test host may use its checked allocator.
        let (base, pinned) = if let Some(heap) = unsafe { h.heap.as_ref() } {
            (heap.write().alloc(BYTES as u64, 16, Kind::Pinned, 0), true)
        } else {
            (h.allocate(BYTES as u64, true).unwrap_or(0), false)
        };
        if base == 0 {
            return Err("guest libc globals allocation failed".into());
        }
        let owned = Self { base, pinned };
        let mut bytes = [0u8; BYTES];
        let word =
            |b: &mut [u8], at: usize, val: u64| b[at..at + 8].copy_from_slice(&val.to_le_bytes());
        word(&mut bytes, 0, guard);
        word(&mut bytes, ENVIRON as usize, owned.empty_environment());
        // Timezone-rule management/program-name metadata remains unmodeled.
        // Use valid empty strings, never real host program names.
        for at in [0x20, 0x28, 0x90, 0xa0, 0xb0] {
            word(&mut bytes, at, base + EMPTY_STRING);
        }
        bytes[0x60..0x64].copy_from_slice(&1i32.to_le_bytes());
        bytes[0x70..0x74].copy_from_slice(&1i32.to_le_bytes());
        bytes[0xd0 + 15] = 1; // IPv6 ::1 in network byte order.
        if !h.write(base, &bytes) {
            let _ = owned.release(h);
            return Err("guest libc global initialization failed".into());
        }
        Ok(owned)
    }
    pub(super) fn release(&self, h: &Host) -> Outcome {
        if self.pinned {
            let heap = unsafe { h.heap.as_ref() }.ok_or("guest libc static heap unavailable")?;
            heap.write().release(self.base, true).map_err(str::to_owned)
        } else if h.release(self.base) {
            Ok(())
        } else {
            Err("guest libc globals release failed".into())
        }
    }
}
