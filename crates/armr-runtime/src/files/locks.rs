//! POSIX record locks belong to the open file description, shared by dup and
//! retained mappings. Windows requires an exact match on every unlock.
use super::*;
use crate::abi::record_lock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Range {
    pub start: u64,
    pub end: u64,
    pub kind: i16,
}
impl Range {
    pub fn len(self) -> u64 {
        if self.end == u64::MAX {
            0
        } else {
            self.end - self.start
        }
    }
    fn overlaps(self, other: Self) -> bool {
        self.start < other.end && other.start < self.end
    }
    fn replace(self, old: &[Self]) -> Vec<Self> {
        let mut result = Vec::new();
        for &range in old {
            if !range.overlaps(self) {
                result.push(range);
                continue;
            }
            if range.start < self.start {
                result.push(Self {
                    end: self.start,
                    ..range
                });
            }
            if range.end > self.end {
                result.push(Self {
                    start: self.end,
                    ..range
                });
            }
        }
        if self.kind != 2 {
            result.push(self);
        }
        result
    }
}

impl Open {
    pub(super) fn control(&mut self, host: &Host, cmd: i32, addr: u64) -> Result<()> {
        if !matches!(cmd, 5 | 6) {
            return Err(22);
        }
        let mut data = [0u8; 32];
        if !host.read(addr, &mut data) {
            return Err(14);
        }
        let kind = i16::from_le_bytes([data[0], data[1]]);
        let origin = i16::from_le_bytes([data[2], data[3]]);
        if !(0..=2).contains(&kind) || !(0..=2).contains(&origin) || cmd == 5 && kind == 2 {
            return Err(22);
        }
        if kind == 0 && !self.read || kind == 1 && !self.write {
            return Err(9);
        }
        let start = i64::from_le_bytes(data[8..16].try_into().map_err(|_| 22)?);
        let len = i64::from_le_bytes(data[16..24].try_into().map_err(|_| 22)?);
        let base = match origin {
            0 => 0,
            1 => self.seek(0, 1)?,
            _ => self.disk()?.metadata().map_err(errno)?.len(),
        };
        let start = (base as i64).checked_add(start).ok_or(75)?;
        let end = start.checked_add(len).ok_or(75)?;
        if start < 0 || end < 0 {
            return Err(22);
        }
        let request = Range {
            start: start.min(end) as u64,
            end: if len == 0 {
                u64::MAX
            } else {
                start.max(end) as u64
            },
            kind,
        };
        let file = self.disk()?;
        if cmd == 5 {
            if let Some(conflict) = record_lock(file, request, true)? {
                data[0..2].copy_from_slice(&conflict.kind.to_le_bytes());
                data[2..4].fill(0);
                data[8..16].copy_from_slice(&conflict.start.to_le_bytes());
                data[16..24].copy_from_slice(&conflict.len().to_le_bytes());
                data[24..28].copy_from_slice(&(-1i32).to_le_bytes());
            } else {
                data[0..2].copy_from_slice(&2i16.to_le_bytes());
                data[24..28].fill(0);
            }
            return write(host, addr, &data);
        }
        let desired = request.replace(&self.locks);
        #[cfg(unix)]
        record_lock(file, request, false)?;
        #[cfg(windows)]
        {
            let previous: Vec<_> = self
                .locks
                .iter()
                .copied()
                .filter(|r| r.overlaps(request))
                .collect();
            let mut acquired: Vec<Range> = Vec::new();
            for (index, &range) in previous.iter().enumerate() {
                if let Err(e) = record_lock(file, Range { kind: 2, ..range }, false) {
                    for &restore in &previous[..index] {
                        record_lock(file, restore, false)?;
                    }
                    return Err(e);
                }
            }
            for &range in &desired {
                if self.locks.contains(&range) && !range.overlaps(request) {
                    continue;
                }
                if let Err(e) = record_lock(file, range, false) {
                    for old in acquired {
                        record_lock(file, Range { kind: 2, ..old }, false)?;
                    }
                    for &restore in &previous {
                        record_lock(file, restore, false)?;
                    }
                    return Err(e);
                }
                acquired.push(range);
            }
        }
        self.locks = desired;
        Ok(())
    }
}
impl Files {
    pub fn release_locks(&self) -> Result<(usize, usize)> {
        let records: Vec<_> = {
            let t = lock(&self.table);
            t.fds.values().chain(t.retained.values()).cloned().collect()
        };
        let mut counts = (0, 0);
        for record in records {
            let mut file = lock(&record);
            if !file.locks.is_empty() {
                counts.0 += 1;
            }
            while let Some(&range) = file.locks.last() {
                record_lock(file.disk()?, Range { kind: 2, ..range }, false)?;
                file.locks.pop();
                counts.1 += 1;
            }
        }
        Ok(counts)
    }
}
