//! JNI string copies belong to the underlying Java identity, so a global
//! alias can release a copy acquired through a local reference.
use super::{
    arrays::Memory,
    handles::{GLOBAL_OBJECT, LOCAL_OBJECT},
    locals::Locals,
    payload::Store,
};
use crate::heap::{Heap, Kind, WritePolicy};
use armr_jni::text::JavaString;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Loan {
    Chars,
    Utf,
    Critical,
}
#[derive(Default)]
pub struct Copies(BTreeMap<u64, (u64, Loan)>);
impl Copies {
    pub fn count(&self, utf: bool) -> usize {
        self.0
            .values()
            .filter(|(_, encoding)| (*encoding == Loan::Utf) == utf)
            .count()
    }
    pub fn clear(&mut self, heap: &Heap) -> Option<()> {
        let mut state = heap.write();
        while let Some((&address, _)) = self.0.first_key_value() {
            state.release(address, true).ok()?;
            self.0.remove(&address);
        }
        Some(())
    }
}
pub struct Call<'a, M> {
    pub heap: &'a Heap,
    pub memory: &'a M,
    pub locals: &'a Locals,
    pub thread: u64,
}
fn identity(refs: &Store, locals: &Locals, thread: u64, reference: u64) -> Option<u64> {
    if thread == 0 || reference == 0 {
        return None;
    }
    let entry = refs.handles.get(GLOBAL_OBJECT, reference).or_else(|| {
        refs.handles
            .get(LOCAL_OBJECT, reference)
            .filter(|_| locals.owner(reference) == thread)
    })?;
    matches!(
        &*entry.payload.name,
        b"Ljava/lang/String;" | b"java/lang/String"
    )
    .then_some(entry.identity)
}

/// Regions are counted in UTF-16 *units*. An MUTF-8 slice may start or end
/// on an unpaired surrogate; it writes no NUL terminator into guest memory.
pub fn region(
    refs: &Store,
    mem: &impl Memory,
    locals: &Locals,
    thread: u64,
    reference: u64,
    utf: bool,
    args: [u64; 3],
) -> i32 {
    let [start, len, destination] = args;
    let Some(id) = identity(refs, locals, thread, reference) else {
        return 0;
    };
    let Ok(value) = JavaString::from_storage(refs.text(id)) else {
        return 0;
    };
    let (Ok(start), Ok(len)) = (usize::try_from(start as i32), usize::try_from(len as i32)) else {
        return -1;
    };
    let Some(units) = start
        .checked_add(len)
        .and_then(|end| value.units().get(start..end))
    else {
        return -1;
    };
    if units.is_empty() {
        return 1;
    }
    let bytes = if utf {
        let Ok(slice) = JavaString::from_units(units) else {
            return 0;
        };
        slice.modified_utf8()
    } else {
        units.iter().flat_map(|u| u.to_le_bytes()).collect()
    };
    i32::from(destination != 0 && mem.write(destination, &bytes))
}
impl<M: Memory> Call<'_, M> {
    pub fn invoke(&self, refs: &mut Store, slot: u32, reference: u64, arg: u64) -> Option<u64> {
        if self.thread == 0 {
            return None;
        }
        let utf = matches!(slot, 168..=170);
        let loan = match slot {
            224 | 225 => Loan::Critical,
            _ if utf => Loan::Utf,
            _ => Loan::Chars,
        };
        // Existing compatibility callers use a null UTF reference for the
        // current exception message. Such a copy may only be returned as null.
        let id = if reference == 0 && matches!(slot, 169 | 170) {
            0
        } else {
            identity(refs, self.locals, self.thread, reference)?
        };
        if matches!(slot, 166 | 170 | 225) {
            if refs.strings.0.get(&arg) != Some(&(id, loan)) {
                return None;
            }
            self.heap.write().release(arg, true).ok()?;
            refs.strings.0.remove(&arg);
            return Some(0);
        }
        let mut bytes = if id == 0 {
            self.locals
                .exception(self.thread)
                .map(|e| e.message.clone())
                .unwrap_or_default()
        } else {
            let value = JavaString::from_storage(refs.text(id)).ok()?;
            match slot {
                164 => return Some(value.units().len() as u64),
                168 => return Some(value.modified_utf8_len() as u64),
                165 | 224 => value.units().iter().flat_map(|u| u.to_le_bytes()).collect(),
                169 => value.modified_utf8(),
                _ => return None,
            }
        };
        bytes.push(0);
        if !utf {
            bytes.push(0);
        }
        let address = self
            .heap
            .write()
            .alloc(bytes.len() as u64, 16, Kind::Pinned, 0);
        if address == 0 {
            return None;
        }
        if self
            .heap
            .store(address, &bytes, None, WritePolicy::Checked, None, None)
            == 0
            || (arg != 0 && !self.memory.write(arg, &[1]))
        {
            self.heap.write().release(address, true).ok()?;
            return None;
        }
        refs.strings.0.insert(address, (id, loan));
        Some(address)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jni::{handles::Entry, payload::Payload};
    #[test]
    fn encoding_and_owner_are_checked_before_release() {
        let heap = Heap::new(0x10000, 4 << 20, [0; 3]).unwrap();
        let mut refs = Store::default();
        for (kind, addr) in [(LOCAL_OBJECT, 11), (GLOBAL_OBJECT, 12)] {
            refs.put(
                kind,
                addr,
                Entry {
                    identity: 11,
                    backend: 0,
                    payload: Payload {
                        method: 0,
                        name: Box::from(&b"Ljava/lang/String;"[..]),
                    },
                },
                b"a\xc0\x80",
            )
            .unwrap();
        }
        let mut locals = Locals::default();
        locals.track(1, 11);
        let mut call = Call {
            heap: &heap,
            memory: &heap,
            locals: &locals,
            thread: 2,
        };
        assert_eq!(call.invoke(&mut refs, 165, 11, 0), None);
        call.thread = 1;
        assert_eq!(call.invoke(&mut refs, 165, 11, 1), None);
        assert_eq!(refs.strings.count(false), 0);
        let a = call.invoke(&mut refs, 165, 11, 0).unwrap();
        assert!(heap.write().release(a, false).is_err());
        assert_eq!(call.invoke(&mut refs, 170, 12, a), None);
        assert_eq!(call.invoke(&mut refs, 166, 12, a), Some(0));
        assert_eq!(call.invoke(&mut refs, 166, 12, a), None);
        let null = call.invoke(&mut refs, 169, 0, 0).unwrap();
        assert_eq!(call.invoke(&mut refs, 170, 12, null), None);
        assert_eq!(call.invoke(&mut refs, 170, 0, null), Some(0));
        call.invoke(&mut refs, 169, 12, 0).unwrap();
        refs.strings.clear(&heap).unwrap();
        assert_eq!(refs.strings.count(true), 0);
    }
}
