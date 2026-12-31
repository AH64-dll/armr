//! Intent stores strong ownership of its immutable data Uri and MIME String,
//! independent of the caller's disposable local/global handles. Hidden global
//! aliases use the shared JNI alias owner and are never returned to the guest.
//! Replaced/reclaimed aliases are queued for the existing VM heap/array
//! reclamation path before a JNI call returns.
use super::{
    alias,
    arrays::Memory,
    dispatch::{argument, Reply},
    handles::{Entry, GLOBAL_OBJECT, LOCAL_OBJECT},
    locals::Locals,
    members::Member,
    payload::{Payload, Store},
    reference::normalize,
    uri,
};
use crate::heap::Heap;
use std::collections::HashMap;
const INTENT: &str = "android/content/Intent";
const URI: &str = "android/net/Uri";
const STRING: &str = "java/lang/String";

#[derive(Clone, Copy, Default)]
struct State {
    data: u64,
    mime: u64,
}
impl State {
    fn present(self) -> bool {
        self.data != 0 || self.mime != 0
    }
}
#[derive(Default)]
pub(crate) struct OwnedData {
    states: HashMap<u64, State>,
    released: Vec<u64>,
}
impl OwnedData {
    fn prepare(&mut self) -> bool {
        // Reserve enough release slots even when one array drops all Intent
        // identities at once; reclamation need not allocate.
        self.states.try_reserve(1).is_ok()
            && self
                .released
                .try_reserve(self.states.len().saturating_add(1).saturating_mul(2))
                .is_ok()
    }
    fn get(&self, id: u64) -> State {
        self.states.get(&id).copied().unwrap_or_default()
    }
    fn release(&mut self, h: u64) {
        if h != 0 {
            self.released.push(h);
        }
    }
    pub(crate) fn discard(&mut self, id: u64) {
        if let Some(old) = self.states.remove(&id) {
            self.release(old.data);
            self.release(old.mime);
        }
    }
    fn replace(&mut self, id: u64, next: State) {
        self.discard(id);
        if next.present() {
            self.states.insert(id, next);
        }
    }
    pub(crate) fn next_release(&mut self) -> u64 {
        self.released.pop().unwrap_or(0)
    }
}

pub(crate) struct Access<'a> {
    pub store: &'a mut Store,
    pub locals: &'a mut Locals,
    pub heap: Option<&'a Heap>,
    pub thread: u64,
}
enum Op {
    GetData,
    GetMime,
    GetDataString,
    GetScheme,
    SetData,
    SetMime,
    SetBoth,
    Unsupported,
}
impl Op {
    fn lookup(kind: u32, name: &str, sig: &str) -> Option<Self> {
        Some(match (kind, name, sig) {
            (0, "getData", "()Landroid/net/Uri;") => Self::GetData,
            (0, "getType", "()Ljava/lang/String;") => Self::GetMime,
            (0, "getDataString", "()Ljava/lang/String;") => Self::GetDataString,
            (0, "getScheme", "()Ljava/lang/String;") => Self::GetScheme,
            (0, "setData", "(Landroid/net/Uri;)Landroid/content/Intent;") => Self::SetData,
            (0, "setType", "(Ljava/lang/String;)Landroid/content/Intent;") => Self::SetMime,
            (
                0,
                "setDataAndType",
                "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
            ) => Self::SetBoth,
            (0, "setDataAndNormalize", "(Landroid/net/Uri;)Landroid/content/Intent;")
            | (0, "setTypeAndNormalize", "(Ljava/lang/String;)Landroid/content/Intent;")
            | (
                0,
                "setDataAndTypeAndNormalize",
                "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
            ) => Self::Unsupported,
            _ => return None,
        })
    }
}
impl Access<'_> {
    fn object(&self, h: u64, class: &str) -> Result<&Entry<Payload>, &'static str> {
        let local = self.thread != 0 && self.locals.owner(h) == self.thread;
        let e = [LOCAL_OBJECT, GLOBAL_OBJECT]
            .into_iter()
            .filter(|&k| k == GLOBAL_OBJECT || local)
            .find_map(|k| self.store.handles.get(k, h))
            .ok_or("invalid or unowned Intent data reference")?;
        if e.backend != 0
            || normalize(
                std::str::from_utf8(&e.payload.name).map_err(|_| "invalid data reference type")?,
            ) != class
        {
            return Err("wrong Intent data reference type");
        }
        Ok(e)
    }
    fn retain(&mut self, h: u64) -> Result<u64, &'static str> {
        if h == 0 {
            return Ok(0);
        }
        alias::make(
            self.store,
            self.locals,
            self.heap.ok_or("JNI guest heap unavailable")?,
            self.thread,
            h,
            2,
            0,
        )
        .ok_or("could not retain Intent data reference")
    }
    pub(crate) fn dispatch(
        &mut self,
        member: &Member,
        kind: u32,
        receiver: u64,
        args: u64,
        mem: &impl Memory,
    ) -> Option<Result<Reply, &'static str>> {
        self.dispatch_with_args(member, kind, receiver, |i| argument(mem, args, i))
    }

    pub(crate) fn dispatch_with_args(
        &mut self,
        member: &Member,
        kind: u32,
        receiver: u64,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Option<Result<Reply, &'static str>> {
        if member.key.is_static
            || normalize(std::str::from_utf8(&member.class_name).ok()?) != INTENT
        {
            return None;
        }
        let op = Op::lookup(
            kind,
            std::str::from_utf8(&member.key.name).ok()?,
            std::str::from_utf8(&member.key.signature).ok()?,
        )?;
        Some(self.invoke(op, receiver, arg))
    }
    fn invoke(
        &mut self,
        op: Op,
        receiver: u64,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<Reply, &'static str> {
        let id = self.object(receiver, INTENT)?.identity;
        let old = self.store.intent_data.get(id);
        match op {
            Op::GetData | Op::GetMime => {
                let (source, class) = if matches!(op, Op::GetData) {
                    (old.data, URI)
                } else {
                    (old.mime, STRING)
                };
                if source == 0 {
                    return Ok(Reply::Bits(0));
                }
                self.object(source, class)?;
                return Ok(Reply::LocalAlias(source));
            }
            Op::GetDataString | Op::GetScheme => {
                if old.data == 0 {
                    return Ok(Reply::Bits(0));
                }
                let e = self.object(old.data, URI)?;
                let text = self.store.text(e.identity);
                return if matches!(op, Op::GetDataString) {
                    Ok(Reply::String(text.to_vec()))
                } else {
                    Ok(uri::scheme_of(text)?.map_or(Reply::Bits(0), Reply::String))
                };
            }
            Op::Unsupported => {
                return Ok(Reply::Throw(
                    "java/lang/UnsupportedOperationException",
                    "Intent data normalization is not implemented in the native host",
                ))
            }
            _ => {}
        }
        // Android setters replace both fields together: setData clears type,
        // setType clears data, setDataAndType preserves only its two arguments.
        let (data, mime) = match op {
            Op::SetData => (arg(0)?, 0),
            Op::SetMime => (0, arg(0)?),
            Op::SetBoth => (arg(0)?, arg(1)?),
            _ => unreachable!(),
        };
        // Validate every source and reserve queue/map storage before ownership
        // or mutation; a failed second global alias rolls back the first.
        if data != 0 {
            self.object(data, URI)?;
        }
        if mime != 0 {
            self.object(mime, STRING)?;
        }
        if !self.store.intent_data.prepare() {
            return Err("Intent retention storage unavailable");
        }
        let newdata = self.retain(data)?;
        let newmime = match self.retain(mime) {
            Ok(h) => h,
            Err(error) => {
                self.store.intent_data.release(newdata);
                return Err(error);
            }
        };
        self.store.intent_data.replace(
            id,
            State {
                data: newdata,
                mime: newmime,
            },
        );
        Ok(Reply::LocalAlias(receiver))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replaces_and_reclaims_real_strong_aliases_transactionally() {
        let (mut store, mut locals) = (Store::default(), Locals::default());
        let heap = Heap::new(0x10000, 16_384, [0; 3]).unwrap();
        for (id, ty, value) in [
            (1, INTENT, b"".as_slice()),
            (2, URI, b"content://owned/data"),
            (3, STRING, b"image/png"),
        ] {
            store
                .put(
                    LOCAL_OBJECT,
                    id,
                    Entry {
                        identity: id,
                        backend: 0,
                        payload: Payload {
                            method: 0,
                            name: ty.as_bytes().into(),
                        },
                    },
                    value,
                )
                .unwrap();
            locals.track(1, id);
        }
        let mut a = Access {
            store: &mut store,
            locals: &mut locals,
            heap: Some(&heap),
            thread: 1,
        };
        assert!(matches!(
            a.invoke(Op::SetBoth, 1, |i| Ok([2, 3][i])),
            Ok(Reply::LocalAlias(1))
        ));
        let state = a.store.intent_data.get(1);
        assert_ne!(state.data, 2);
        assert_eq!(
            a.store
                .handles
                .get(GLOBAL_OBJECT, state.data)
                .unwrap()
                .identity,
            2
        );
        assert_eq!(
            a.store
                .handles
                .get(GLOBAL_OBJECT, state.mime)
                .unwrap()
                .identity,
            3
        );
        assert!(a.store.handles.remove(LOCAL_OBJECT, 2, true));
        assert!(a.store.handles.remove(LOCAL_OBJECT, 3, true));
        assert!(!a.store.reclaim(2));
        assert!(!a.store.reclaim(3));
        assert!(
            matches!(a.invoke(Op::GetData,1,|_|panic!()),Ok(Reply::LocalAlias(h)) if h==state.data)
        );
        assert!(
            matches!(a.invoke(Op::GetScheme,1,|_|panic!()),Ok(Reply::String(v)) if v==b"content")
        );
        assert!(a
            .invoke(Op::SetBoth, 1, |i| Ok([state.data, 999][i]))
            .is_err());
        assert_eq!(a.store.intent_data.get(1).data, state.data);
        assert_eq!(a.store.intent_data.next_release(), 0);
        assert!(matches!(
            a.invoke(Op::SetMime, 1, |_| Ok(state.mime)),
            Ok(Reply::LocalAlias(1))
        ));
        assert_eq!(a.store.intent_data.get(1).data, 0);
        let final_mime = a.store.intent_data.get(1).mime;
        assert_ne!(final_mime, state.mime);
        for released in [state.mime, state.data] {
            assert_eq!(a.store.intent_data.next_release(), released);
            assert!(a.store.handles.remove(GLOBAL_OBJECT, released, false));
            assert!(heap.write().release(released, false).is_ok());
        }
        assert!(a.store.reclaim(2));
        assert!(!a.store.reclaim(3));
        assert!(a.store.handles.remove(LOCAL_OBJECT, 1, true));
        assert!(a.store.reclaim(1));
        assert_eq!(a.store.intent_data.next_release(), final_mime);
        assert!(a.store.handles.remove(GLOBAL_OBJECT, final_mime, false));
        assert!(heap.write().release(final_mime, false).is_ok());
        assert!(a.store.reclaim(3));
        assert_eq!(a.store.intent_data.next_release(), 0);
    }
}
