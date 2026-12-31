//! Primitive JNI arrays are keyed by object identity. A local reference and
//! its global alias refer to the same data, including outstanding copies.
use super::primitive::Element;
use crate::heap::{Heap, Kind, WritePolicy};
use std::collections::HashMap;
const LIMIT: usize = 64 << 20;
type Result<T> = std::result::Result<T, &'static str>;
pub trait Memory {
    fn read(&self, address: u64, out: &mut [u8]) -> bool;
    fn write(&self, address: u64, bytes: &[u8]) -> bool;
}
#[derive(Default)]
pub struct Arrays {
    pub objects: super::objects::Objects,
    data: HashMap<u64, Array>,
    loans: HashMap<u64, Loan>,
}
struct Loan {
    id: u64,
    element: Element,
    critical: bool,
}
struct Array {
    element: Element,
    bytes: Vec<u8>,
}
fn storage(tag: usize, count: usize) -> Result<Array> {
    let element = Element::decode(tag).ok_or("invalid primitive array type")?;
    let width = element.width();
    let size = count
        .checked_mul(width)
        .filter(|&n| n <= LIMIT)
        .ok_or("invalid primitive array size")?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| "array allocation failed")?;
    bytes.resize(size, 0);
    Ok(Array { element, bytes })
}
impl Array {
    fn region(&mut self, start: usize, count: usize) -> Result<&mut [u8]> {
        let end = start
            .checked_add(count)
            .filter(|&n| n <= self.bytes.len() / self.element.width())
            .ok_or("array region exceeds its bounds")?;
        Ok(&mut self.bytes[start * self.element.width()..end * self.element.width()])
    }
}
/// Errors have observable Java precedence: null at the caller, then kind,
/// bounds, then the first unassignable reference element after a copied prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CopyError {
    Store,
    Bounds,
    Unmodeled,
    Allocation,
}
pub(super) fn section(
    start: i32,
    count: i32,
    len: usize,
) -> std::result::Result<std::ops::Range<usize>, CopyError> {
    let i = usize::try_from(start).map_err(|_| CopyError::Bounds)?;
    let n = usize::try_from(count).map_err(|_| CopyError::Bounds)?;
    let end = i
        .checked_add(n)
        .filter(|e| *e <= len)
        .ok_or(CopyError::Bounds)?;
    Ok(i..end)
}
impl Arrays {
    pub(super) fn system_copy(
        &mut self,
        src: u64,
        at: i32,
        dst: u64,
        to: i32,
        n: i32,
    ) -> std::result::Result<(), CopyError> {
        let (Some(a), Some(b)) = (self.data.get(&src), self.data.get(&dst)) else {
            if self.data.contains_key(&src) || self.data.contains_key(&dst) {
                return Err(CopyError::Store);
            }
            return self.objects.system_copy(src, at, dst, to, n);
        };
        if a.element != b.element {
            return Err(CopyError::Store);
        }
        let w = a.element.width();
        let ar = section(at, n, a.bytes.len() / w)?;
        let br = section(to, n, b.bytes.len() / w)?;
        let from = (ar.start * w)..(ar.end * w);
        let dest = (br.start * w)..(br.end * w);
        if src == dst {
            self.data
                .get_mut(&src)
                .unwrap()
                .bytes
                .copy_within(from, dest.start);
        } else if n != 0 {
            // Different checked identities. Move the Vec header, not the backing
            // bytes: one copy, no additional memory proportional to the source.
            let source = std::mem::take(&mut self.data.get_mut(&src).unwrap().bytes);
            self.data.get_mut(&dst).unwrap().bytes[dest].copy_from_slice(&source[from]);
            self.data.get_mut(&src).unwrap().bytes = source;
        }
        Ok(())
    }

    pub fn create(&mut self, heap: &Heap, tag: usize, count: usize) -> Result<u64> {
        let array = storage(tag, count)?;
        let id = super::reference::allocate(heap, 1, array.element.signature(), &[])
            .ok_or("array reference allocation failed")?;
        self.data.insert(id, array);
        Ok(id)
    }
    pub fn insert(&mut self, id: u64, tag: usize, bytes: &[u8]) -> Result<()> {
        let kind = Element::decode(tag).ok_or("invalid primitive array type")?;
        if id == 0 || bytes.len() % kind.width() != 0 {
            return Err("invalid array input");
        }
        if let Some(a) = self.data.get(&id) {
            if bytes.is_empty() && Element::decode(tag) == Some(a.element) {
                return Ok(());
            }
            return Err("duplicate array identity");
        }
        let mut array = storage(tag, bytes.len() / kind.width())?;
        array.bytes.copy_from_slice(bytes);
        array.element.normalize(&mut array.bytes);
        self.data.insert(id, array);
        Ok(())
    }
    pub fn count(&self, tag: usize, loans: bool) -> usize {
        if loans {
            self.loans
                .values()
                .filter(|a| Element::decode(tag) == Some(a.element))
                .count()
        } else {
            self.data
                .values()
                .filter(|a| Element::decode(tag) == Some(a.element))
                .count()
        }
    }
    pub fn len(&self, id: u64, tag: usize) -> Option<usize> {
        let a = self.data.get(&id)?;
        (Element::decode(tag) == Some(a.element) || tag == 0)
            .then_some(a.bytes.len() / a.element.width())
    }
    pub fn bytes(&self, id: u64, tag: usize) -> Option<&[u8]> {
        let a = self.data.get(&id)?;
        (Element::decode(tag) == Some(a.element)).then_some(a.bytes.as_slice())
    }
    pub(super) fn byte_region(&mut self, id: u64, offset: usize, n: usize) -> Option<&mut [u8]> {
        self.array(id, 1).ok()?.region(offset, n).ok()
    }
    pub fn prefix(&mut self, id: u64, tag: usize, bytes: &[u8]) -> Result<()> {
        let a = self.array(id, tag)?;
        if bytes.len() % a.element.width() != 0 {
            return Err("misaligned array update");
        }
        let count = bytes.len().min(a.bytes.len());
        a.bytes[..count].copy_from_slice(&bytes[..count]);
        a.element.normalize(&mut a.bytes[..count]);
        Ok(())
    }
    fn array(&mut self, id: u64, tag: usize) -> Result<&mut Array> {
        self.data
            .get_mut(&id)
            .filter(|a| Element::decode(tag) == Some(a.element) || tag == 0)
            .ok_or("array identity or type is invalid")
    }
    pub fn transfer(
        &mut self,
        mem: &impl Memory,
        id: u64,
        tag: usize,
        write: bool,
        args: [u64; 3],
    ) -> Result<()> {
        let [start, count, address] = args;
        let array = self.array(id, tag)?;
        let element = array.element;
        let buf = array.region(start as u32 as usize, count as u32 as usize)?;
        if buf.is_empty() {
            return Ok(());
        }
        if address == 0 {
            return Err("null array transfer address");
        }
        let ok = if write {
            mem.read(address, buf)
        } else {
            mem.write(address, buf)
        };
        if ok && write {
            element.normalize(buf);
        }
        ok.then_some(()).ok_or("invalid array transfer address")
    }
    pub fn acquire(
        &mut self,
        heap: &Heap,
        mem: &impl Memory,
        id: u64,
        tag: usize,
        copy: u64,
    ) -> Result<u64> {
        let a = self.array(id, tag)?;
        let actual = a.element;
        let n = a.bytes.len().max(1);
        let addr = heap.write().alloc(n as u64, 16, Kind::Pinned, 0);
        if addr == 0 {
            return Err("array copy allocation failed");
        }
        let bytes = if a.bytes.is_empty() {
            &[0][..]
        } else {
            &a.bytes
        };
        if heap.store(addr, bytes, None, WritePolicy::Checked, None, None) == 0
            || (copy != 0 && !mem.write(copy, &[1]))
        {
            heap.write().release(addr, true)?;
            return Err("array copy or isCopy output is invalid");
        }
        self.loans.insert(
            addr,
            Loan {
                id,
                element: actual,
                critical: tag == 0,
            },
        );
        Ok(addr)
    }
    pub fn release(
        &mut self,
        heap: &Heap,
        id: u64,
        tag: usize,
        addr: u64,
        mode: u32,
    ) -> Result<()> {
        let loan = self.loans.get(&addr).ok_or("unknown array copy")?;
        if loan.id != id
            || loan.critical != (tag == 0)
            || (tag != 0 && Some(loan.element) != Element::decode(tag))
            || mode > 2
        {
            return Err("array ownership or mode is invalid");
        }
        let a = self
            .data
            .get_mut(&id)
            .filter(|a| a.element == loan.element)
            .ok_or("array missing")?;
        if mode != 2 && !a.bytes.is_empty() && heap.load(addr, &mut a.bytes, None, false, None) == 0
        {
            return Err("array copy is unreadable");
        }
        if mode != 2 {
            a.element.normalize(&mut a.bytes);
        }
        // JNI_COMMIT keeps the copy live. Mode zero and JNI_ABORT release it.
        if mode != 1 {
            heap.write().release(addr, true)?;
            self.loans.remove(&addr);
        }
        Ok(())
    }
    pub fn remove(&mut self, heap: &Heap, id: Option<u64>) -> Result<()> {
        if id.is_some_and(|i| !self.data.contains_key(&i)) {
            return Ok(());
        }
        let mut state = heap.write();
        let mut error = None;
        self.loans.retain(|&addr, loan| {
            if error.is_some() || id.is_some_and(|i| i != loan.id) {
                return true;
            }
            error = state.release(addr, true).err();
            error.is_some()
        });
        if let Some(e) = error {
            return Err(e);
        }
        if let Some(id) = id {
            self.data.remove(&id);
        } else {
            self.data.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    impl Memory for Heap {
        fn read(&self, a: u64, buf: &mut [u8]) -> bool {
            self.load(a, buf, None, false, None) != 0
        }
        fn write(&self, a: u64, buf: &[u8]) -> bool {
            self.store(a, buf, None, WritePolicy::Checked, None, None) != 0
        }
    }
    #[test]
    fn equal_width_kinds_are_distinct_and_raw_values_round_trip() {
        let heap = Heap::new(0x10000, 4 << 20, [0; 3]).unwrap();
        let mut a = Arrays::default();
        let area = heap.write().alloc(32, 16, Kind::Normal, 0);
        for (tag, wrong, bytes) in [
            (b'Z' as usize, 1, vec![0, 1]),
            (b'C' as usize, b'S' as usize, vec![0x3d, 0xd8, 0x42, 0xde]),
            (b'S' as usize, b'C' as usize, vec![0x00, 0x80, 0xff, 0x7f]),
            (
                b'F' as usize,
                4,
                [0x7fc01234_u32.to_le_bytes(), 0x80000000_u32.to_le_bytes()].concat(),
            ),
            (
                b'D' as usize,
                8,
                [
                    0x7ff8123456789abc_u64.to_le_bytes(),
                    0x8000000000000000_u64.to_le_bytes(),
                ]
                .concat(),
            ),
        ] {
            let id = a.create(&heap, tag, 2).unwrap();
            assert_eq!(a.len(id, tag), Some(2));
            assert_eq!(a.len(id, wrong), None);
            assert!(Memory::write(&heap, area, &bytes));
            assert!(a.transfer(&heap, id, wrong, true, [0, 2, area]).is_err());
            assert!(a
                .transfer(&heap, id, tag, true, [u64::MAX, 1, area])
                .is_err());
            a.transfer(&heap, id, tag, true, [0, 2, area]).unwrap();
            assert_eq!(a.bytes(id, tag), Some(bytes.as_slice()));
            let loan = a.acquire(&heap, &heap, id, tag, 0).unwrap();
            assert!(a.release(&heap, id, wrong, loan, 0).is_err());
            assert!(a.release(&heap, id, 0, loan, 0).is_err());
            assert!(Memory::write(&heap, loan, &[0; 16][..bytes.len()]));
            a.release(&heap, id, tag, loan, 1).unwrap();
            assert!(Memory::write(&heap, loan, &bytes));
            a.release(&heap, id, tag, loan, 2).unwrap();
            assert!(a.bytes(id, tag).unwrap().iter().all(|&u| u == 0));
            assert_eq!(a.count(tag, true), 0);
            let loan = a.acquire(&heap, &heap, id, 0, 0).unwrap();
            assert!(Memory::write(&heap, loan, &bytes));
            a.release(&heap, id, 0, loan, 0).unwrap();
            assert_eq!(a.bytes(id, tag), Some(bytes.as_slice()));
            a.remove(&heap, Some(id)).unwrap();
            heap.write().release(id, false).unwrap();
        }
        heap.write().release(area, false).unwrap();
    }
    #[test]
    fn critical_and_ordinary_copies() {
        let heap = Heap::new(0x10000, 4 << 20, [0; 3]).unwrap();
        let mut arrays = Arrays::default();
        let flag = heap.write().alloc(8, 16, Kind::Normal, 0);
        for width in [1, 4, 8] {
            let id = arrays.create(&heap, width, 2).unwrap();
            assert!(arrays.acquire(&heap, &heap, id, width, 1).is_err());
            assert_eq!(arrays.count(width, true), 0);
            assert!(Memory::write(&heap, flag, &[0, 9]));
            let addr = arrays.acquire(&heap, &heap, id, 0, flag).unwrap();
            let mut bytes = [0; 2];
            assert!(Memory::read(&heap, flag, &mut bytes));
            assert_eq!(bytes, [1, 9]);
            assert!(heap.write().release(addr, false).is_err());
            assert!(Memory::write(&heap, addr, &[7]));
            assert!(arrays.release(&heap, id, width, addr, 0).is_err());
            assert!(arrays.release(&heap, id, 0, addr, 3).is_err());
            arrays.release(&heap, id, 0, addr, 1).unwrap();
            assert!(Memory::write(&heap, addr, &[8]));
            arrays.release(&heap, id, 0, addr, 2).unwrap();
            assert_eq!(arrays.bytes(id, width).unwrap()[0], 7);
            assert!(arrays.release(&heap, id, 0, addr, 0).is_err());
            let addr = arrays.acquire(&heap, &heap, id, width, 0).unwrap();
            assert!(Memory::write(&heap, addr, &[9]));
            arrays.release(&heap, id, width, addr, 0).unwrap();
            assert_eq!(arrays.bytes(id, width).unwrap()[0], 9);
            assert!(arrays
                .transfer(&heap, id, width, false, [u64::MAX, 0, flag])
                .is_err());
            assert!(arrays.transfer(&heap, id, width, false, [2, 0, 0]).is_ok());
            arrays.remove(&heap, Some(id)).unwrap();
        }
    }
}
