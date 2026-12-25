//! Bounded, immutable host-granted asset streams. A stream owns no descriptor
//! or directory. Aliases share one cursor and close state; its host generation
//! retires every associated stream even a guest-retained global.
use super::{Env, Error, Object, Ref, ThreadKey, Vm};
use crate::array::Element;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
pub const MAX_ASSET_STREAMS: usize = 4096;
pub struct AssetSession(Arc<AtomicBool>);
impl Default for AssetSession {
    fn default() -> Self {
        Self(Arc::new(AtomicBool::new(true)))
    }
}
impl Drop for AssetSession {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release)
    }
}
#[derive(Debug)]
struct Cursor {
    data: Option<Arc<[u8]>>,
    pos: usize,
}
#[derive(Debug)]
pub(super) struct Stream {
    owner: Arc<AtomicBool>,
    cursor: Mutex<Cursor>,
    slots: Arc<AtomicUsize>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.slots.fetch_sub(1, Ordering::Relaxed);
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetOp {
    Read,
    Available,
    ReadArray {
        target: Ref,
        region: Option<(i32, i32)>,
    },
    Skip(i64),
    Close,
}
#[derive(Debug, PartialEq, Eq)]
pub enum AssetError {
    Vm(Error),
    Ownership,
    Closed,
    NullArray,
    Bounds,
}
impl From<Error> for AssetError {
    fn from(e: Error) -> Self {
        Self::Vm(e)
    }
}
impl Vm {
    /// Only a host adapter with an authenticated owner asset grant can
    /// create a stream. No duplicate byte payload or ambient filesystem.
    pub fn new_asset_stream(
        &mut self,
        caller: (ThreadKey, Env),
        owner: &AssetSession,
        data: Arc<[u8]>,
    ) -> Result<Ref, Error> {
        let (t, e) = caller;
        self.ready(t, e)?;
        if !self.classes.contains_key("java/io/InputStream") {
            return Err(Error::InvalidClass);
        }
        if !owner.0.load(Ordering::Acquire) || data.len() > 128 * 1024 * 1024 {
            return Err(Error::InvalidRange);
        }
        if self
            .stream_slots
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(1).filter(|count| *count <= MAX_ASSET_STREAMS)
            })
            .is_err()
        {
            self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
            return Ok(Ref::NULL);
        }
        let body = Stream {
            owner: owner.0.clone(),
            cursor: Mutex::new(Cursor {
                data: Some(data),
                pos: 0,
            }),
            slots: self.stream_slots.clone(),
        };
        match self.local(t, e, Arc::new(Object::Stream(body))) {
            Err(Error::Capacity) => {
                self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
                Ok(Ref::NULL)
            }
            out => out,
        }
    }
    pub fn live_asset_streams(&self) -> usize {
        self.stream_slots.load(Ordering::Relaxed)
    }
    /// Bounds/type and target byte-array copy are validated before advancing
    /// the shared cursor. EOF is distinct from a zero-length request or error.
    pub fn asset_stream(
        &self,
        caller: (ThreadKey, Env),
        owner: &AssetSession,
        target: Ref,
        op: AssetOp,
    ) -> Result<i64, AssetError> {
        let (t, e) = caller;
        self.ready(t, e)?;
        let obj = self.object(t, target)?;
        let Object::Stream(body) = obj.as_ref() else {
            return Err(AssetError::Ownership);
        };
        if !Arc::ptr_eq(&body.owner, &owner.0) || !body.owner.load(Ordering::Acquire) {
            return Err(AssetError::Ownership);
        }
        let mut s = body.cursor.lock().map_err(|_| Error::InvalidRange)?;
        if op == AssetOp::Close {
            s.data = None;
            return Ok(0);
        }
        let data = s.data.as_ref().ok_or(AssetError::Closed)?;
        let remaining = &data[s.pos..];
        match op {
            AssetOp::Available => Ok(remaining.len() as i64),
            AssetOp::Read => {
                let Some(&value) = remaining.first() else {
                    return Ok(-1);
                };
                s.pos += 1;
                Ok(i64::from(value))
            }
            AssetOp::Skip(requested) => {
                let n = (requested.max(0) as u64).min(remaining.len() as u64);
                s.pos += n as usize;
                Ok(n as i64)
            }
            AssetOp::ReadArray { target, region } => {
                if target == Ref::NULL {
                    return Err(AssetError::NullArray);
                }
                let a = self.array(t, e, target)?;
                let (offset, count) = region.unwrap_or((0, a.len() as i32));
                let n = a.bytes_in(Element::Byte, offset, count).map_err(|e| {
                    if e == Error::InvalidRange {
                        AssetError::Bounds
                    } else {
                        e.into()
                    }
                })?;
                if n == 0 {
                    return Ok(0);
                }
                if remaining.is_empty() {
                    return Ok(-1);
                }
                let count = n.min(remaining.len());
                a.set(Element::Byte, offset, count as i32, &remaining[..count])?;
                s.pos += count;
                Ok(count as i64)
            }
            AssetOp::Close => unreachable!(),
        }
    }
}
