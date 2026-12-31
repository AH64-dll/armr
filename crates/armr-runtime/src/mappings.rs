//! Guest file mappings. Linux can privately map packaged assets on demand.
//! Mutable sources use bounded transfers and shared writes are synchronized
//! on msync, munmap and shutdown.
use crate::call::{Call, Outcome};
use crate::Host;
use armr_bionic::Errno;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const PAGE: u64 = 4096;
/// Files move in pieces, because the file system limits one transfer.
const PIECE: u64 = 4 << 20;

const READ: u64 = 1;
const WRITE: u64 = 2;
const EXECUTE: u64 = 4;

const TYPE: u64 = 0xf;
const SHARED: u64 = 1;
const PRIVATE: u64 = 2;
const FIXED: u64 = 0x10;
const ANONYMOUS: u64 = 0x20;

const NO_MEMORY: Errno = Errno(12);

/// An open file that stays open for the mapping.
struct File {
    host: Host,
    handle: u64,
}
impl Drop for File {
    fn drop(&mut self) {
        self.host.file_drop(self.handle);
    }
}

#[derive(Clone)]
struct Mapping {
    length: u64,
    protection: u64,
    /// Changes go back to the file.
    shared: bool,
    /// The guest was able to change it since it was mapped.
    written: bool,
    file: Option<Arc<File>>,
    offset: u64,
    /// Bytes that came from the file; the rest is past its end.
    filled: u64,
}

impl Mapping {
    /// Cuts the part after `length` off.
    fn split(&mut self, length: u64) -> Self {
        let mut right = self.clone();
        right.length -= length;
        right.offset += length;
        right.filled = self.filled.saturating_sub(length);
        self.length = length;
        self.filled = self.filled.min(length);
        right
    }
    fn continues(&self, next: &Self) -> bool {
        let same_file = match (&self.file, &next.file) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) && self.offset + self.length == next.offset,
            _ => false,
        };
        same_file && self.protection == next.protection && self.written == next.written
    }
    /// Writes changes back. An unreadable mapping is opened up first, which
    /// is harmless: the caller is about to drop it or restores it.
    fn write_back(&self, host: &Host, address: u64) -> Result<(), Errno> {
        let Some(file) = self.file.as_ref().filter(|_| self.shared && self.written) else {
            return Ok(());
        };
        let hidden = self.protection & (READ | EXECUTE) == 0;
        if hidden && !host.map_protect(address, self.length, READ | WRITE) {
            return Err(Errno::IO);
        }
        let mut done = 0;
        while done < self.filled {
            let size = PIECE.min(self.filled - done);
            let from = address + done;
            if host.file_pwrite(file.handle, from, size, self.offset + done) != size as i64 {
                crate::log(&format!(
                    "ISOMR_BIONIC_MAPPING_WRITEBACK result=fail address={from:#x} length={size}"
                ));
                return Err(Errno::IO);
            }
            done += size;
        }
        if hidden && !host.map_protect(address, self.length, self.protection) {
            return Err(Errno::IO);
        }
        Ok(())
    }
}

/// The mappings by address; neighbours that agree are one entry.
type Table = BTreeMap<u64, Mapping>;

#[derive(Default)]
pub struct Mappings(Mutex<Table>);

fn split(table: &mut Table, address: u64) {
    if let Some((&start, mapping)) = table.range_mut(..address).next_back() {
        if address < start + mapping.length {
            let right = mapping.split(address - start);
            table.insert(address, right);
        }
    }
}
/// Only intervals inside the operation and their two boundary neighbours
/// can have become adjacent-and-equivalent. Walk those ordered keys only.
/// Avoid allocating one key per unrelated mapping on every mprotect/msync.
fn merge_window(table: &mut Table, start: u64, end: u64) {
    use std::ops::Bound::{Excluded, Included};
    let Some(mut left) = table
        .range(..start)
        .next_back()
        .or_else(|| table.range(start..=end).next())
        .map(|(&k, _)| k)
    else {
        return;
    };
    while let Some((&right, _)) = table.range((Excluded(left), Included(end))).next() {
        let (a, b) = (&table[&left], &table[&right]);
        if a.length == right - left && a.continues(b) {
            let tail = table.remove(&right).expect("enumerated mapping");
            let head = table.get_mut(&left).expect("preceding mapping");
            head.length += tail.length;
            head.filled += tail.filled;
        } else {
            left = right;
        }
    }
}
/// The mapped pieces of `address..end`, if they leave no hole.
fn covered(table: &Table, address: u64, end: u64) -> bool {
    let first = table
        .range(..=address)
        .next_back()
        .map_or(address, |m| *m.0);
    let mut next = address;
    for (&start, mapping) in table.range(first..end) {
        if start > next {
            return false;
        }
        next = next.max(start + mapping.length);
    }
    next >= end
}
/// Page-aligned `address..end` of a guest range, or None.
fn range(address: u64, length: u64) -> Option<(u64, u64)> {
    let length = length.checked_next_multiple_of(PAGE)?;
    (length != 0 && address % PAGE == 0).then_some((address, address.checked_add(length)?))
}

impl Mappings {
    fn lock(&self) -> MutexGuard<'_, Table> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub fn count(&self) -> usize {
        self.lock().len()
    }
    pub fn shutdown(&self, host: &Host) -> Result<(), String> {
        let mut table = self.lock();
        if !host.release_file_locks() {
            return Err("file locks were not released".into());
        }
        while let Some(entry) = table.first_entry() {
            let (address, mapping) = (*entry.key(), entry.get());
            mapping
                .write_back(host, address)
                .map_err(|_| "shared file mapping writeback failed")?;
            if !host.map_release(address, mapping.length) {
                return Err(format!("mapping {address:#x} was not released"));
            }
            entry.remove();
        }
        Ok(())
    }
}

fn report(c: &Call, name: &str, result: &str) {
    let r = &c.registers;
    let arguments: Vec<_> = r.x[..6].iter().map(|x| format!("{x:#x}")).collect();
    crate::log(&format!(
        "ISOMR_BIONIC_{name} result={result} arguments={} caller={:#x}",
        arguments.join(","),
        r.saved[11]
    ));
}
/// Sets errno and returns -1 (`MAP_FAILED`) on failure.
fn finish(c: &mut Call, name: &str, result: Result<u64, Errno>) -> Outcome {
    match result {
        Ok(value) => {
            static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *TRACE.get_or_init(|| {
                std::env::var_os("ARMR_TRACE_MAPPINGS").as_deref()
                    == Some(std::ffi::OsStr::new("1"))
            }) {
                report(c, name, "pass");
            }
            c.ret(value)
        }
        Err(errno) => {
            report(c, name, &format!("fail errno={}", errno.0));
            c.errno_failure(errno.0)
        }
    }
}

/// Fills a writable fresh range from the file; returns how much it had.
fn fill(host: &Host, file: &File, address: u64, length: u64, offset: u64) -> Result<u64, Errno> {
    if let Some(n) = host.immutable_view(file.handle, address, length, offset) {
        return Ok(n);
    }
    let mut done = 0;
    while done < length {
        let size = PIECE.min(length - done);
        let count = host.file_pread(file.handle, address + done, size, offset + done);
        done += u64::try_from(count).map_err(|_| Errno::ACCES)?;
        if count < size as i64 {
            break;
        }
    }
    Ok(done)
}

fn map(c: &Call) -> Result<u64, Errno> {
    let (hint, offset) = (c.x(0), c.x(5));
    // `prot`, `flags` and `fd` are ints.
    let (protection, flags) = (c.x(2) & 0xffff_ffff, c.x(3) & 0xffff_ffff);
    let anonymous = flags & ANONYMOUS != 0;
    let fixed = flags & FIXED != 0;
    let start = if fixed { hint } else { 0 };
    let (_, end) = range(start, c.x(1)).ok_or(Errno::INVAL)?;
    let length = end - start;
    if protection > READ | WRITE | EXECUTE
        || !matches!(flags & TYPE, SHARED | PRIVATE)
        || !anonymous && (offset % PAGE != 0 || offset > i64::MAX as u64 - length)
    {
        return Err(Errno::INVAL);
    }
    let host = c.host;
    let file = if anonymous {
        None
    } else {
        let handle = host.file_retain(c.x(4) as i32);
        if handle == 0 {
            return Err(Errno::BADF);
        }
        let host = *host;
        Some(Arc::new(File { host, handle }))
    };
    let writable = file.as_ref().is_some_and(|f| host.file_writable(f.handle));
    let mut mapping = Mapping {
        length,
        protection,
        shared: flags & TYPE == SHARED && writable,
        written: protection & WRITE != 0,
        file,
        offset: if anonymous { 0 } else { offset },
        filled: 0,
    };
    // A file is copied in before its mapping gets the guest's protection.
    let first = if anonymous { protection } else { READ | WRITE };
    // The table lock keeps a fixed range from changing meanwhile.
    let mappings = &c.runtime.mappings;
    let mut table = fixed.then(|| mappings.lock());
    let address = if let Some(table) = &mut table {
        replace(host, table, start, end)?;
        if !host.map_discard(start, length) || !host.map_protect(start, length, first) {
            return Err(NO_MEMORY);
        }
        start
    } else {
        let address = host.map_reserve(length, first, hint);
        if address == 0 {
            return Err(NO_MEMORY);
        }
        if anonymous && protection & EXECUTE != 0 {
            host.map_protect(address, length, protection);
        }
        address
    };
    if let Some(file) = &mapping.file {
        let filled = fill(host, file, address, length, offset).and_then(|filled| {
            let done = host.map_protect(address, length, protection);
            done.then_some(filled).ok_or(NO_MEMORY)
        });
        match filled {
            Ok(filled) => mapping.filled = filled,
            Err(errno) => {
                if !host.map_release(address, length) {
                    report(c, "MMAP", "leak");
                }
                return Err(errno);
            }
        }
    }
    table
        .unwrap_or_else(|| mappings.lock())
        .insert(address, mapping);
    Ok(address)
}
/// Takes `start..end` out of the table for a `MAP_FIXED` mapping. Only
/// memory that is mapped already can be replaced.
fn replace(host: &Host, table: &mut Table, start: u64, end: u64) -> Result<(), Errno> {
    if !covered(table, start, end) {
        return Err(NO_MEMORY);
    }
    split(table, start);
    split(table, end);
    for (&address, mapping) in table.range(start..end) {
        mapping.write_back(host, address)?;
    }
    while let Some((&at, _)) = table.range(start..end).next() {
        table.remove(&at);
    }
    Ok(())
}
pub fn mmap(c: &mut Call) -> Outcome {
    let result = map(c);
    finish(c, "MMAP", result)
}

pub fn munmap(c: &mut Call) -> Outcome {
    let result = unmap(c)?;
    finish(c, "MUNMAP", result)
}
fn unmap(c: &Call) -> Result<Result<u64, Errno>, String> {
    let Some((start, end)) = range(c.x(0), c.x(1)) else {
        return Ok(Err(Errno::INVAL));
    };
    let mut table = c.runtime.mappings.lock();
    split(&mut table, start);
    split(&mut table, end);
    for (&address, mapping) in table.range(start..end) {
        if let Err(errno) = mapping.write_back(c.host, address) {
            return Ok(Err(errno));
        }
    }
    while let Some((&address, mapping)) = table.range(start..end).next() {
        if !c.host.map_release(address, mapping.length) {
            return Err(format!("munmap could not release {address:#x}"));
        }
        table.remove(&address);
    }
    Ok(Ok(0))
}

pub fn mprotect(c: &mut Call) -> Outcome {
    let result = protect(c);
    finish(c, "MPROTECT", result)
}
fn protect(c: &Call) -> Result<u64, Errno> {
    let (start, end) = range(c.x(0), c.x(1)).ok_or(Errno::INVAL)?;
    let protection = c.x(2) & 0xffff_ffff;
    let mut table = c.runtime.mappings.lock();
    if protection > READ | WRITE | EXECUTE || !covered(&table, start, end) {
        return Err(Errno::INVAL);
    }
    if !c.host.map_protect(start, end - start, protection) {
        return Err(NO_MEMORY);
    }
    split(&mut table, start);
    split(&mut table, end);
    for (_, mapping) in table.range_mut(start..end) {
        mapping.protection = protection;
        mapping.written |= mapping.file.is_some() && protection & WRITE != 0;
    }
    merge_window(&mut table, start, end);
    Ok(0)
}

pub fn madvise(c: &mut Call) -> Outcome {
    let result = advise(c);
    finish(c, "MADVISE", result)
}
fn advise(c: &Call) -> Result<u64, Errno> {
    const DONT_NEED: u64 = 4;
    let (start, end) = range(c.x(0), c.x(1)).ok_or(Errno::INVAL)?;
    let table = c.runtime.mappings.lock();
    if !covered(&table, start, end) {
        return Err(Errno::INVAL);
    }
    match c.x(2) & 0xffff_ffff {
        DONT_NEED => {
            let first = table.range(..=start).next_back().map_or(start, |m| *m.0);
            if table.range(first..end).any(|(_, m)| m.file.is_some()) {
                return Err(Errno::INVAL);
            }
            let done = c.host.map_discard(start, end - start);
            done.then_some(0).ok_or(NO_MEMORY)
        }
        // Access patterns, MADV_FREE, huge pages and core dumps are hints.
        0..=3 | 8 | 14..=17 => Ok(0),
        _ => Err(Errno::INVAL),
    }
}

pub fn msync(c: &mut Call) -> Outcome {
    let result = sync(c);
    finish(c, "MSYNC", result)
}
fn sync(c: &Call) -> Result<u64, Errno> {
    let (start, end) = range(c.x(0), c.x(1)).ok_or(Errno::INVAL)?;
    let mut table = c.runtime.mappings.lock();
    if !covered(&table, start, end) {
        return Err(NO_MEMORY);
    }
    split(&mut table, start);
    split(&mut table, end);
    let result = table
        .range(start..end)
        .try_for_each(|(&address, mapping)| mapping.write_back(c.host, address));
    merge_window(&mut table, start, end);
    result.map(|()| 0)
}

#[cfg(all(test, unix))]
mod tests {
    use crate::testing::Guest;
    const PAGE: u64 = 4096;
    const NONE: u64 = u64::MAX;

    fn count(guest: &Guest) -> usize {
        guest.runtime.mappings.count()
    }

    #[test]
    fn anonymous_split_and_merge() {
        let guest = Guest::new();
        let map = |a: &[u64]| guest.call("mmap", a);
        let at = map(&[0, 3 * PAGE - 7, 0, 0x4022, NONE, 0]);
        assert_eq!((at % PAGE, count(&guest)), (0, 1));
        assert_eq!(guest.call("mprotect", &[at + PAGE, PAGE, 3]), 0);
        assert_eq!(count(&guest), 3);
        guest.write(at + PAGE, b"x");
        assert_eq!(guest.call("madvise", &[at + PAGE, PAGE, 4]), 0);
        assert_eq!(guest.bytes(at + PAGE, 1), [0]);
        assert_eq!(guest.call("mprotect", &[at, 3 * PAGE, 3]), 0);
        assert_eq!(count(&guest), 1);
        // A fixed mapping replaces what is there and needs it to be there.
        guest.write(at + PAGE, b"x");
        assert_eq!(map(&[at + PAGE, PAGE, 3, 0x32, NONE, 0]), at + PAGE);
        assert_eq!(guest.bytes(at + PAGE, 1), [0]);
        assert_eq!(map(&[at + 2 * PAGE, 2 * PAGE, 3, 0x32, NONE, 0]), NONE);
        assert_eq!(guest.errno(), 12);
        assert_eq!(guest.call("munmap", &[at + PAGE, PAGE]), 0);
        assert_eq!(count(&guest), 2);
        assert_eq!(guest.call("mprotect", &[at, 3 * PAGE, 3]), NONE);
        for bad in [
            [0, 0, 3, 0x22, NONE, 0],
            [0, PAGE, 8, 0x22, NONE, 0],
            [0, PAGE, 3, 0x20, NONE, 0],
            [0, PAGE, 1, 2, 0, 5],
            [0, NONE, 3, 0x22, NONE, 0],
        ] {
            assert_eq!(map(&bad), NONE);
            assert_eq!(guest.errno(), 22);
        }
        assert_eq!(map(&[0, PAGE, 1, 2, 9999, 0]), NONE);
        assert_eq!(guest.errno(), 9);
        guest
            .runtime
            .mappings
            .shutdown(&guest.runtime.host)
            .unwrap();
        assert_eq!((count(&guest), guest.mapped()), (0, 0));
    }

    #[test]
    fn files() {
        let path = std::env::temp_dir().join(format!("armr-map-{}", std::process::id()));
        let content: Vec<u8> = (0..6000).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &content).unwrap();
        let guest = Guest::new();
        guest.write(guest.data, format!("{}\0", path.display()).as_bytes());
        let fd = guest.call("open", &[guest.data, 2, 0]);
        let private = guest.call("mmap", &[0, 5000, 3, 2, fd, 0]);
        // The whole last page comes from the file, then zeros.
        assert_eq!(guest.bytes(private, 6000), content);
        assert_eq!(guest.bytes(private + 6000, 2192), [0; 2192]);
        guest.write(private, b"private");
        let shared = guest.call("mmap64", &[0, 8192, 3, 1, fd, 0]);
        let tail = guest.call("mmap", &[0, 1, 1, 1, fd, PAGE]);
        assert_eq!(guest.bytes(tail, 4), content[4096..4100]);
        assert_eq!(guest.call("close", &[fd]), 0);
        guest.write(shared + 10, b"shared");
        guest.write(shared + 5000, b"later");
        guest.write(shared + 7000, b"past the end");
        assert_eq!(guest.call("msync", &[shared, PAGE, 4]), 0);
        let on_disk = std::fs::read(&path).unwrap();
        assert_eq!(on_disk[10..16], *b"shared");
        assert_eq!(on_disk[5000..5005], content[5000..5005]);
        // Changes made before the mapping became read-only are kept.
        assert_eq!(guest.call("mprotect", &[shared, 8192, 1]), 0);
        assert_eq!(guest.call("munmap", &[shared, 8192]), 0);
        guest
            .runtime
            .mappings
            .shutdown(&guest.runtime.host)
            .unwrap();
        let on_disk = std::fs::read(&path).unwrap();
        assert_eq!(on_disk.len(), 6000);
        assert_eq!(on_disk[5000..5005], *b"later");
        assert_eq!(on_disk[..10], content[..10]);
        std::fs::remove_file(path).unwrap();
    }
}
