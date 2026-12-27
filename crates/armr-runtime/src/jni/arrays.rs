//! Primitive JNI arrays are keyed by object identity. A local reference and
//! its global alias refer to the same data, including outstanding copies.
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
    width: usize,
    critical: bool,
}
struct Array {
    width: usize,
    bytes: Vec<u8>,
}
fn descriptor(width: usize) -> Result<&'static str> {
    match width {
        1 => Ok("[B"),
        4 => Ok("[I"),
        8 => Ok("[J"),
        _ => Err("invalid primitive array type"),
    }
}
fn storage(width: usize, count: usize) -> Result<Array> {
    descriptor(width)?;
    let size = count
        .checked_mul(width)
        .filter(|&n| n <= LIMIT)
        .ok_or("invalid primitive array size")?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| "array allocation failed")?;
    bytes.resize(size, 0);
    Ok(Array { width, bytes })
}
impl Array {
    fn region(&mut self, start: usize, count: usize) -> Result<&mut [u8]> {
        let end = start
            .checked_add(count)
            .filter(|&n| n <= self.bytes.len() / self.width)
            .ok_or("array region exceeds its bounds")?;
        Ok(&mut self.bytes[start * self.width..end * self.width])
    }
}
impl Arrays {
    pub fn create(&mut self, heap: &Heap, width: usize, count: usize) -> Result<u64> {
        let array = storage(width, count)?;
        let id = super::reference::allocate(heap, 1, descriptor(width)?, &[])
            .ok_or("array reference allocation failed")?;
        self.data.insert(id, array);
        Ok(id)
    }
    pub fn insert(&mut self, id: u64, width: usize, bytes: &[u8]) -> Result<()> {
        descriptor(width)?;
        if id == 0 || bytes.len() % width != 0 {
            return Err("invalid array input");
        }
        if let Some(a) = self.data.get(&id) {
            if bytes.is_empty() && a.width == width {
                return Ok(());
            }
            return Err("duplicate array identity");
        }
        let mut array = storage(width, bytes.len() / width)?;
        array.bytes.copy_from_slice(bytes);
        self.data.insert(id, array);
        Ok(())
    }
    pub fn count(&self, width: usize, loans: bool) -> usize {
        if loans {
            self.loans.values().filter(|a| a.width == width).count()
        } else {
            self.data.values().filter(|a| a.width == width).count()
        }
    }
    pub fn len(&self, id: u64, width: usize) -> Option<usize> {
        let a = self.data.get(&id)?;
        (width == a.width || width == 0).then_some(a.bytes.len() / a.width)
    }
    pub fn bytes(&self, id: u64, width: usize) -> Option<&[u8]> {
        let a = self.data.get(&id)?;
        (a.width == width).then_some(a.bytes.as_slice())
    }
    pub fn prefix(&mut self, id: u64, width: usize, bytes: &[u8]) -> Result<()> {
        let a = self.array(id, width)?;
        if bytes.len() % a.width != 0 {
            return Err("misaligned array update");
        }
        let count = bytes.len().min(a.bytes.len());
        a.bytes[..count].copy_from_slice(&bytes[..count]);
        Ok(())
    }
    fn array(&mut self, id: u64, width: usize) -> Result<&mut Array> {
        self.data
            .get_mut(&id)
            .filter(|a| a.width == width || width == 0)
            .ok_or("array identity or type is invalid")
    }
    pub fn transfer(
        &mut self,
        mem: &impl Memory,
        id: u64,
        width: usize,
        write: bool,
        args: [u64; 3],
    ) -> Result<()> {
        let [start, count, address] = args;
        let buf = self
            .array(id, width)?
            .region(start as u32 as usize, count as u32 as usize)?;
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
        ok.then_some(()).ok_or("invalid array transfer address")
    }
    pub fn acquire(
        &mut self,
        heap: &Heap,
        mem: &impl Memory,
        id: u64,
        width: usize,
        copy: u64,
    ) -> Result<u64> {
        let a = self.array(id, width)?;
        let actual = a.width;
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
                width: actual,
                critical: width == 0,
            },
        );
        Ok(addr)
    }
    pub fn release(
        &mut self,
        heap: &Heap,
        id: u64,
        width: usize,
        addr: u64,
        mode: u32,
    ) -> Result<()> {
        let loan = self.loans.get(&addr).ok_or("unknown array copy")?;
        if loan.id != id
            || loan.critical != (width == 0)
            || (width != 0 && loan.width != width)
            || mode > 2
        {
            return Err("array ownership or mode is invalid");
        }
        let a = self.array(id, loan.width)?;
        if mode != 2 && !a.bytes.is_empty() && heap.load(addr, &mut a.bytes, None, false, None) == 0
        {
            return Err("array copy is unreadable");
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
