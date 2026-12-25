//! Checked directory stream snapshots and Android LP64 dirent64 output.
//! Native listing is staged outside the process-wide guest memory lock.
use crate::{DispatchError, Errno, Return};
use armr_memory::{heap::GuestHeap, AddressSpace, Fault, MappingKey};
use armr_platform::contained::Entry;
use std::collections::BTreeMap;
const DIRENT: usize = 280;
const MAX_OPEN: usize = 128;
const MAX_ENTRIES: usize = 16384;
const PREFIX: u64 = 0x4449_5200_0000_0000;
pub(crate) const NAMES: &[&str] = &["opendir", "readdir", "readdir64", "closedir", "rewinddir"];
pub(crate) struct Snapshot<'a> {
    pub entries: Result<Vec<Entry>, Errno>,
    pub _reservation: std::sync::MutexGuard<'a, ()>,
}
struct Record {
    entries: Vec<Entry>,
    pos: usize,
    addr: u64,
    key: MappingKey,
}
pub(crate) struct Directories {
    records: BTreeMap<u64, Record>,
    total: usize,
    next: u64,
}
impl Default for Directories {
    fn default() -> Self {
        Self {
            records: BTreeMap::new(),
            total: 0,
            next: 1,
        }
    }
}
fn pointer(value: Result<u64, Errno>) -> Return {
    match value {
        Ok(x0) => Return {
            x0,
            set_errno: None,
        },
        Err(e) => Return {
            x0: 0,
            set_errno: Some(e),
        },
    }
}
impl Directories {
    pub(crate) fn available(&self) -> Result<(), Errno> {
        if self.records.len() >= MAX_OPEN || self.total >= MAX_ENTRIES || self.next >= 1u64 << 40 {
            Err(Errno::MFILE)
        } else {
            Ok(())
        }
    }
    fn open(
        &mut self,
        entries: Vec<Entry>,
        map: &mut AddressSpace,
        heap: &mut GuestHeap,
    ) -> Result<Return, DispatchError> {
        if let Err(e) = self.available() {
            return Ok(pointer(Err(e)));
        }
        if self
            .total
            .checked_add(entries.len())
            .is_none_or(|n| n > MAX_ENTRIES)
        {
            return Ok(pointer(Err(Errno::MFILE)));
        }
        let addr = match heap.pin(map, DIRENT as u64) {
            Ok(a) => a,
            Err(Fault::Limit | Fault::Exhausted | Fault::Overflow) => {
                return Ok(pointer(Err(Errno(12))))
            }
            Err(e) => return Err(DispatchError::HeapFault(e)),
        };
        let key = map
            .mapping_key(addr, DIRENT)
            .map_err(DispatchError::HeapFault)?;
        // DIR* is opaque. Nonreused token avoids stale stream pointers closing
        // another stream when its pinned dirent buffer address is recycled.
        let token = PREFIX | self.next;
        self.next += 1;
        self.total += entries.len();
        self.records.insert(
            token,
            Record {
                entries,
                pos: 0,
                addr,
                key,
            },
        );
        Ok(pointer(Ok(token)))
    }
    pub(crate) fn call(
        &mut self,
        name: &str,
        args: [u64; 6],
        prepared: Option<Snapshot<'_>>,
        map: &mut AddressSpace,
        heap: Option<&mut GuestHeap>,
    ) -> Result<Return, DispatchError> {
        if name == "opendir" {
            let Snapshot {
                entries: result,
                _reservation: _hold,
            } = prepared.ok_or(DispatchError::HeapUnavailable)?;
            return match result {
                Ok(entries) => self.open(entries, map, heap.ok_or(DispatchError::HeapUnavailable)?),
                Err(e) => Ok(pointer(Err(e))),
            };
        }
        let Some(record) = self.records.get_mut(&args[0]) else {
            return Ok(if matches!(name, "readdir" | "readdir64") {
                pointer(Err(Errno::BADF))
            } else {
                Return::from_libc(Err(Errno::BADF))
            });
        };
        if !record.key.matches(map, record.addr, DIRENT) {
            return Err(DispatchError::HeapFault(Fault::Unmapped));
        }
        match name {
            "readdir" | "readdir64" => {
                let Some(entry) = record.entries.get(record.pos) else {
                    return Ok(pointer(Ok(0)));
                };
                if entry.name.len() > 255 || entry.name.contains(&0) {
                    return Ok(pointer(Err(Errno::OVERFLOW)));
                }
                let mut bytes = [0; DIRENT];
                bytes[..8].copy_from_slice(&entry.inode.to_le_bytes());
                // Baseline's snapshot offset remains 0, reclen fixed 280.
                bytes[16..18].copy_from_slice(&(DIRENT as u16).to_le_bytes());
                bytes[18] = entry.kind;
                bytes[19..19 + entry.name.len()].copy_from_slice(&entry.name);
                map.write(record.addr, &bytes)
                    .map_err(DispatchError::HeapFault)?;
                record.pos += 1;
                Ok(pointer(Ok(record.addr)))
            }
            "rewinddir" => {
                record.pos = 0;
                Ok(Return::from_libc(Ok(0)))
            }
            "closedir" => {
                heap.ok_or(DispatchError::HeapUnavailable)?
                    .unpin(map, record.addr)
                    .map_err(DispatchError::HeapFault)?;
                self.total -= record.entries.len();
                self.records.remove(&args[0]);
                Ok(Return::from_libc(Ok(0)))
            }
            _ => unreachable!(),
        }
    }
}
