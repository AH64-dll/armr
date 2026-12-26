//! Android LP64 56-byte struct tm. Only numeric fields cross the boundary;
//! original runtime's tm_zone field was null, never a borrowed host pointer.
use crate::{DispatchError, Errno, GuestMemory, Return};
use armr_memory::{heap::GuestHeap, AddressSpace, Fault, MappingKey};
use armr_platform::calendar::{self, BrokenDown};
use std::collections::BTreeMap;
const SIZE: usize = 56;
pub(crate) const NAMES: &[&str] = &[
    "gmtime",
    "gmtime_r",
    "localtime",
    "localtime_r",
    "mktime",
    "timegm",
];

pub fn decode(bytes: &[u8; SIZE]) -> BrokenDown {
    let field = |i: usize| i32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    BrokenDown {
        sec: field(0),
        min: field(1),
        hour: field(2),
        mday: field(3),
        mon: field(4),
        year: field(5),
        wday: field(6),
        yday: field(7),
        isdst: field(8),
        utc_offset: i64::from_le_bytes(bytes[40..48].try_into().unwrap()),
    }
}
pub fn encode(v: BrokenDown) -> [u8; SIZE] {
    let mut bytes = [0; SIZE];
    for (i, n) in [
        v.sec, v.min, v.hour, v.mday, v.mon, v.year, v.wday, v.yday, v.isdst,
    ]
    .into_iter()
    .enumerate()
    {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&n.to_le_bytes());
    }
    bytes[40..48].copy_from_slice(&v.utc_offset.to_le_bytes());
    // padding and tm_zone remain zero.
    bytes
}
fn time_errno(e: std::io::Error) -> Errno {
    if e.kind() == std::io::ErrorKind::Unsupported {
        Errno::NOTSUP
    } else {
        Errno::OVERFLOW
    }
}
pub(crate) fn fail(name: &str, e: Errno) -> Return {
    Return {
        x0: if matches!(name, "mktime" | "timegm") {
            u64::MAX
        } else {
            0
        },
        set_errno: Some(e),
    }
}
pub(crate) struct Destination {
    address: u64,
    key: MappingKey,
    whole_region: bool,
    generation: u64,
}
impl Destination {
    fn new(address: u64, mem: &AddressSpace) -> Result<Self, Errno> {
        GuestMemory::check_write(mem, address, SIZE)?;
        let whole = mem.mapping_key(address, SIZE);
        let whole_region = whole.is_ok();
        let key = whole
            .or_else(|_| mem.mapping_key(address, 1))
            .map_err(|_| Errno::FAULT)?;
        Ok(Self {
            address,
            key,
            whole_region,
            generation: mem.generation(),
        })
    }
    fn write(&self, mem: &mut AddressSpace, bytes: &[u8; SIZE]) -> Result<(), Errno> {
        // Ordinary single-region output can survive unrelated map edits;
        // a supported joined-page output uses the conservative map generation.
        let live = if self.whole_region {
            self.key.matches(mem, self.address, SIZE)
        } else {
            self.key.matches(mem, self.address, 1) && mem.generation() == self.generation
        };
        if !live {
            return Err(Errno::FAULT);
        }
        GuestMemory::write(mem, self.address, bytes)
    }
}
pub(crate) enum Input {
    Epoch {
        seconds: i64,
        out: Option<Destination>,
    },
    Calendar {
        value: BrokenDown,
        out: Destination,
    },
}
pub(crate) enum Prepared {
    Static([u8; SIZE]),
    Copy {
        out: Destination,
        bytes: [u8; SIZE],
        result: u64,
    },
}
pub(crate) enum Publication {
    Complete(Return),
    Static([u8; SIZE]),
}
impl Prepared {
    pub(crate) fn publish(self, name: &str, mem: &mut AddressSpace) -> Publication {
        match self {
            Self::Static(bytes) => Publication::Static(bytes),
            Self::Copy { out, bytes, result } => {
                Publication::Complete(match out.write(mem, &bytes) {
                    Ok(()) => Return {
                        x0: result,
                        set_errno: None,
                    },
                    Err(e) => fail(name, e),
                })
            }
        }
    }
}
/// Snapshot the entire guest input and original destination allocation under a
/// short map read lease. No timezone operation runs while this lease is held.
pub(crate) fn stage(name: &str, a: [u64; 6], mem: &AddressSpace) -> Result<Input, Errno> {
    if matches!(name, "mktime" | "timegm") {
        let mut bytes = [0; SIZE];
        GuestMemory::read(mem, a[0], &mut bytes)?;
        let out = Destination::new(a[0], mem)?;
        return Ok(Input::Calendar {
            value: decode(&bytes),
            out,
        });
    }
    let mut bytes = [0; 8];
    GuestMemory::read(mem, a[0], &mut bytes)?;
    let seconds = i64::from_le_bytes(bytes);
    let out = if name.ends_with("_r") {
        Some(Destination::new(a[1], mem)?)
    } else {
        None
    };
    Ok(Input::Epoch { seconds, out })
}
/// UTC/local conversion is pure/host calendar work: no guest map lock and no
/// pointer to host tz storage is retained between staging and publication.
pub(crate) fn compute(name: &str, input: Input) -> Result<Prepared, Errno> {
    match input {
        Input::Calendar { value, out } => {
            let (seconds, normalized) = match name {
                "mktime" => calendar::local_seconds(value),
                _ => calendar::utc_seconds(value),
            }
            .map_err(time_errno)?;
            Ok(Prepared::Copy {
                out,
                bytes: encode(normalized),
                result: seconds as u64,
            })
        }
        Input::Epoch { seconds, out } => {
            let normalized = if name.starts_with("localtime") {
                calendar::local(seconds)
            } else {
                calendar::utc(seconds)
            }
            .map_err(time_errno)?;
            let bytes = encode(normalized);
            if let Some(out) = out {
                let result = out.address;
                Ok(Prepared::Copy { out, bytes, result })
            } else {
                Ok(Prepared::Static(bytes))
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Results(BTreeMap<u32, (u64, MappingKey)>);
impl Results {
    /// The predecessor gives one per-thread static tm storage shared by
    /// gmtime/localtime. Pin outside normal malloc/free authority, check full
    /// mapping provenance, and release it during real thread detach.
    pub(crate) fn write(
        &mut self,
        tid: u32,
        bytes: &[u8; SIZE],
        mem: &mut AddressSpace,
        heap: &mut GuestHeap,
    ) -> Result<Return, DispatchError> {
        let addr = if let Some((address, key)) = self.0.get(&tid) {
            if !key.matches(mem, *address, SIZE) {
                return Err(DispatchError::HeapFault(Fault::Unmapped));
            }
            *address
        } else {
            let address = match heap.pin(mem, SIZE as u64) {
                Ok(a) => a,
                Err(Fault::Limit | Fault::Exhausted | Fault::Overflow) => {
                    return Ok(fail("gmtime", Errno(12)))
                }
                Err(e) => return Err(DispatchError::HeapFault(e)),
            };
            let key = mem
                .mapping_key(address, SIZE)
                .map_err(DispatchError::HeapFault)?;
            if let Err(e) = mem.write(address, bytes) {
                heap.unpin(mem, address).map_err(DispatchError::HeapFault)?;
                return Err(DispatchError::HeapFault(e));
            }
            self.0.insert(tid, (address, key));
            return Ok(Return {
                x0: address,
                set_errno: None,
            });
        };
        mem.write(addr, bytes).map_err(DispatchError::HeapFault)?;
        Ok(Return {
            x0: addr,
            set_errno: None,
        })
    }
    pub(crate) fn release(
        &mut self,
        tid: u32,
        mem: &mut AddressSpace,
        heap: Option<&mut GuestHeap>,
    ) -> Result<(), Errno> {
        if let Some((addr, key)) = self.0.get(&tid) {
            if !key.matches(mem, *addr, SIZE) {
                return Err(Errno::FAULT);
            }
            heap.ok_or(Errno::FAULT)?
                .unpin(mem, *addr)
                .map_err(|_| Errno::FAULT)?;
            self.0.remove(&tid);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use armr_memory::Permissions;
    #[test]
    fn staged_calendar_output_checks_allocation_not_unrelated_map_generation() {
        let mut mem = AddressSpace::new(256, 8);
        mem.map(0x1000, 8, Permissions::RW, &[]).unwrap();
        mem.map(0x2000, SIZE, Permissions::RW, &[]).unwrap();
        let args = [0x1000, 0x2000, 0, 0, 0, 0];
        let ready = compute("gmtime_r", stage("gmtime_r", args, &mem).unwrap()).unwrap();
        mem.map(0x3000, 8, Permissions::RW, &[]).unwrap();
        assert!(matches!(
            ready.publish("gmtime_r", &mut mem),
            Publication::Complete(Return {
                x0: 0x2000,
                set_errno: None
            })
        ));
        let ready = compute("gmtime_r", stage("gmtime_r", args, &mem).unwrap()).unwrap();
        mem.unmap(0x2000).unwrap();
        mem.map(0x2000, SIZE, Permissions::RW, &[0x77; SIZE])
            .unwrap();
        assert!(matches!(
            ready.publish("gmtime_r", &mut mem),
            Publication::Complete(Return {
                x0: 0,
                set_errno: Some(Errno::FAULT)
            })
        ));
        let mut preserved = [0; SIZE];
        mem.read(0x2000, &mut preserved).unwrap();
        assert_eq!(preserved, [0x77; SIZE]);
    }
}
