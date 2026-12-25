//! Backing stores for the baseline byte, jint and jlong array operations.
//! Values are guest little-endian bits. Aliased refs point to one array.
use crate::vm::Error;
use std::{
    ops::Range,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};
const MAX_PER_ARRAY: usize = 64 * 1024 * 1024;
const MAX_LIVE_ARRAY_BYTES: usize = 256 * 1024 * 1024;
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Element {
    Byte,
    Int,
    Long,
}
impl Element {
    fn width(self) -> usize {
        match self {
            Self::Byte => 1,
            Self::Int => 4,
            Self::Long => 8,
        }
    }
}
#[derive(Debug)]
pub(crate) struct Array {
    kind: Element,
    count: usize,
    data: Mutex<Vec<u8>>,
    bytes: usize,
    budget: Arc<AtomicUsize>,
}
impl Drop for Array {
    fn drop(&mut self) {
        self.budget.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}
impl Array {
    pub fn new(kind: Element, length: i32, budget: Arc<AtomicUsize>) -> Result<Self, Error> {
        let count = usize::try_from(length).map_err(|_| Error::InvalidRange)?;
        let bytes = count
            .checked_mul(kind.width())
            .filter(|n| *n <= MAX_PER_ARRAY)
            .ok_or(Error::Capacity)?;
        // Charge before allocating and drop the charge even on reserve failure.
        budget
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                v.checked_add(bytes).filter(|n| *n <= MAX_LIVE_ARRAY_BYTES)
            })
            .map_err(|_| Error::Capacity)?;
        let mut array = Self {
            kind,
            count,
            data: Mutex::default(),
            bytes,
            budget,
        };
        let data = array.data.get_mut().map_err(|_| Error::InvalidRange)?;
        data.try_reserve_exact(bytes).map_err(|_| Error::Capacity)?;
        data.resize(bytes, 0);
        Ok(array)
    }
    pub fn descriptor(&self) -> &'static str {
        match self.kind {
            Element::Byte => "[B",
            Element::Int => "[I",
            Element::Long => "[J",
        }
    }
    pub fn len(&self) -> usize {
        self.count
    }
    fn range(&self, kind: Element, start: i32, count: i32) -> Result<Range<usize>, Error> {
        if kind != self.kind {
            return Err(Error::WrongKind);
        }
        let start = usize::try_from(start).map_err(|_| Error::InvalidRange)?;
        let count = usize::try_from(count).map_err(|_| Error::InvalidRange)?;
        let end = start
            .checked_add(count)
            .filter(|n| *n <= self.count)
            .ok_or(Error::InvalidRange)?;
        Ok(start * kind.width()..end * kind.width())
    }
    pub fn bytes_in(&self, kind: Element, start: i32, count: i32) -> Result<usize, Error> {
        Ok(self.range(kind, start, count)?.len())
    }
    pub fn read(&self, kind: Element, start: i32, count: i32) -> Result<Vec<u8>, Error> {
        let r = self.range(kind, start, count)?;
        let mut out = Vec::new();
        out.try_reserve_exact(r.len())
            .map_err(|_| Error::Capacity)?;
        out.extend_from_slice(&self.data.lock().map_err(|_| Error::InvalidRange)?[r]);
        Ok(out)
    }
    pub fn set(&self, kind: Element, start: i32, count: i32, input: &[u8]) -> Result<(), Error> {
        let r = self.range(kind, start, count)?;
        if r.len() != input.len() {
            return Err(Error::InvalidRange);
        }
        self.data.lock().map_err(|_| Error::InvalidRange)?[r].copy_from_slice(input);
        Ok(())
    }
}
