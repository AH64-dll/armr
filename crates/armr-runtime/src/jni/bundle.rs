//! In-process scalar contents of an Android Bundle/BaseBundle/PersistableBundle.
//! State follows the Java object identity, not a local or global JNI handle.
use super::dispatch::{Call, Reply};
use super::reference::assignable;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scalar {
    Int(u32),
    Long(u64),
    Bool(bool),
}
#[derive(Default, Clone)]
struct Fields {
    named: HashMap<Vec<u8>, Scalar>,
    // Android allows null keys; keep null distinct from the empty string.
    null: Option<Scalar>,
}
impl Fields {
    fn len(&self) -> usize {
        self.named.len() + usize::from(self.null.is_some())
    }
    fn get(&self, key: Option<&[u8]>) -> Option<Scalar> {
        match key {
            Some(key) => self.named.get(key).copied(),
            None => self.null,
        }
    }
}
#[derive(Default)]
pub(crate) struct Bundles(HashMap<u64, Fields>);
impl Bundles {
    pub fn discard(&mut self, id: u64) {
        self.0.remove(&id);
    }
    pub(crate) fn snapshot(&mut self, source: u64, dest: u64) -> bool {
        if self.0.contains_key(&dest) {
            return false;
        }
        let Some(copy) = self.0.get(&source).cloned() else {
            return false;
        };
        self.0.insert(dest, copy);
        true
    }
    // A Bundle object exists even when empty. Intent extras are optional:
    // a non-null empty Bundle and a missing extras Bundle are distinguishable.
    fn transfer(&mut self, dest: u64, source: u64, bundle_source: bool, replace: bool) {
        if source == dest {
            return; // putExtras(this), replaceExtras(this), Bundle.putAll(this)
        }
        let fields = self
            .0
            .get(&source)
            .cloned()
            .or_else(|| bundle_source.then(Fields::default));
        match (fields, replace) {
            (None, true) => self.discard(dest),
            (None, false) => {}
            (Some(copy), true) => {
                self.0.insert(dest, copy);
            }
            (Some(copy), false) => {
                let target = self.0.entry(dest).or_default();
                target.named.extend(copy.named);
                if copy.null.is_some() {
                    target.null = copy.null;
                }
            }
        }
    }
    fn set(&mut self, id: u64, key: Option<&[u8]>, value: Scalar) {
        let fields = self.0.entry(id).or_default();
        match key {
            Some(k) => {
                if let Some(v) = fields.named.get_mut(k) {
                    *v = value;
                } else {
                    fields.named.insert(k.into(), value);
                }
            }
            None => fields.null = Some(value),
        }
    }
    fn remove(&mut self, id: u64, key: Option<&[u8]>) {
        if let Some(fields) = self.0.get_mut(&id) {
            match key {
                Some(k) => {
                    fields.named.remove(k);
                }
                None => fields.null = None,
            }
            if fields.len() == 0 {
                self.discard(id);
            }
        }
    }
    fn read(&self, id: u64, key: Option<&[u8]>) -> Option<Scalar> {
        self.0.get(&id)?.get(key)
    }
}

pub(super) fn class(c: &str) -> bool {
    matches!(
        c,
        "android/os/Bundle" | "android/os/BaseBundle" | "android/os/PersistableBundle"
    )
}
#[derive(Copy, Clone)]
enum ValueType {
    Bool,
    Int,
    Long,
}
impl ValueType {
    fn pack(self, bits: u64) -> Scalar {
        match self {
            Self::Bool => Scalar::Bool(bits as u8 != 0),
            Self::Int => Scalar::Int(bits as u32),
            Self::Long => Scalar::Long(bits),
        }
    }
    fn get(self, value: Option<Scalar>, default: u64) -> u64 {
        match (self, value.unwrap_or_else(|| self.pack(default))) {
            (Self::Bool, Scalar::Bool(b)) => u64::from(b),
            (Self::Int, Scalar::Int(i)) => u64::from(i),
            (Self::Long, Scalar::Long(l)) => l,
            // Android getters use the caller's default for a value of the wrong type.
            _ => match self.pack(default) {
                Scalar::Bool(b) => u64::from(b),
                Scalar::Int(i) => u64::from(i),
                Scalar::Long(l) => l,
            },
        }
    }
}
enum Op {
    Get(ValueType, bool),
    Put(ValueType),
    Has,
    Remove,
    Size,
    Empty,
    Clear,
}
impl Op {
    fn method(kind: u32, name: &str, signature: &str) -> Option<Self> {
        use ValueType::*;
        Some(match (kind, name, signature) {
            (6, "putBoolean", "(Ljava/lang/String;Z)V") => Self::Put(Bool),
            (6, "putInt", "(Ljava/lang/String;I)V") => Self::Put(Int),
            (6, "putLong", "(Ljava/lang/String;J)V") => Self::Put(Long),
            (3, "getBoolean", "(Ljava/lang/String;)Z") => Self::Get(Bool, false),
            (3, "getBoolean", "(Ljava/lang/String;Z)Z") => Self::Get(Bool, true),
            (1, "getInt", "(Ljava/lang/String;)I") => Self::Get(Int, false),
            (1, "getInt", "(Ljava/lang/String;I)I") => Self::Get(Int, true),
            (2, "getLong", "(Ljava/lang/String;)J") => Self::Get(Long, false),
            (2, "getLong", "(Ljava/lang/String;J)J") => Self::Get(Long, true),
            (3, "containsKey", "(Ljava/lang/String;)Z") => Self::Has,
            (6, "remove", "(Ljava/lang/String;)V") => Self::Remove,
            (1, "size", "()I") => Self::Size,
            (3, "isEmpty", "()Z") => Self::Empty,
            (6, "clear", "()V") => Self::Clear,
            _ => return None,
        })
    }
}
impl Call<'_> {
    fn copy_extras(
        &self,
        source: u64,
        receiver_class: &str,
        source_class: &str,
        replace: bool,
    ) -> Result<Reply, &'static str> {
        let id = |handle, expected| {
            let o = self.object(handle)?;
            let name =
                std::str::from_utf8(&o.payload.name).map_err(|_| "invalid extras class name")?;
            if !assignable(name, expected) {
                return Err("invalid extras transfer object type");
            }
            Ok(o.identity)
        };
        let dst = id(self.receiver, receiver_class)?;
        let fluent = receiver_class == "android/content/Intent";
        // Only replaceExtras(Bundle) allows a null source; that clears mExtras.
        if source == 0 && !(fluent && replace && source_class == "android/os/Bundle") {
            return Ok(Reply::Throw(
                "java/lang/NullPointerException",
                "extras source",
            ));
        }
        let src = if source != 0 {
            Some(id(source, source_class)?)
        } else {
            None
        };
        let mut store = self
            .store
            .bundles
            .lock()
            .map_err(|_| "extras store unavailable")?;
        match src {
            Some(src) => {
                store.transfer(dst, src, source_class != "android/content/Intent", replace)
            }
            None => store.discard(dst),
        }
        Ok(if fluent {
            Reply::LocalAlias(self.receiver)
        } else {
            Reply::Bits(0)
        })
    }
    pub(super) fn intent_extras(
        &self,
        kind: u32,
        name: &str,
        sig: &str,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<Reply, &'static str> {
        use ValueType::*;
        // Android primitive overloads; do not treat an unknown overload as
        // a successful mutation. This is not Parcel or Java-object storage.
        if kind == 0 && matches!(name, "putExtras" | "replaceExtras") {
            let class = match sig {
                "(Landroid/os/Bundle;)Landroid/content/Intent;" => "android/os/Bundle",
                "(Landroid/content/Intent;)Landroid/content/Intent;" => "android/content/Intent",
                _ => return Ok(Reply::Unmatched),
            };
            return self.copy_extras(
                arg(0)?,
                "android/content/Intent",
                class,
                name == "replaceExtras",
            );
        }
        let op = match (kind, name, sig) {
            (0, "getExtras", "()Landroid/os/Bundle;") => None,
            (0, "putExtra", "(Ljava/lang/String;I)Landroid/content/Intent;") => Some(Op::Put(Int)),
            (0, "putExtra", "(Ljava/lang/String;J)Landroid/content/Intent;") => Some(Op::Put(Long)),
            (0, "putExtra", "(Ljava/lang/String;Z)Landroid/content/Intent;") => Some(Op::Put(Bool)),
            (1, "getIntExtra", "(Ljava/lang/String;I)I") => Some(Op::Get(Int, true)),
            (2, "getLongExtra", "(Ljava/lang/String;J)J") => Some(Op::Get(Long, true)),
            (3, "getBooleanExtra", "(Ljava/lang/String;Z)Z") => Some(Op::Get(Bool, true)),
            (3, "hasExtra", "(Ljava/lang/String;)Z") => Some(Op::Has),
            (6, "removeExtra", "(Ljava/lang/String;)V") => Some(Op::Remove),
            (0, "putExtra", s)
                if s.starts_with("(Ljava/lang/String;")
                    && s.ends_with(")Landroid/content/Intent;") =>
            {
                return Ok(unsupported_value())
            }
            _ => return Ok(Reply::Unmatched),
        };
        let receiver = self.object(self.receiver)?;
        if !assignable(
            std::str::from_utf8(&receiver.payload.name).map_err(|_| "invalid Intent type")?,
            "android/content/Intent",
        ) {
            return Err("invalid Intent receiver");
        }
        let id = receiver.identity;
        let Some(op) = op else {
            let store = self
                .store
                .bundles
                .lock()
                .map_err(|_| "extras store unavailable")?;
            return Ok(if store.0.contains_key(&id) {
                Reply::ExtrasSnapshot(id)
            } else {
                Reply::Bits(0)
            });
        };
        let reply = self.scalar_value(id, &op, arg)?;
        Ok(if matches!(op, Op::Put(_)) {
            Reply::LocalAlias(self.receiver)
        } else {
            reply
        })
    }
    pub(super) fn bundle(
        &self,
        kind: u32,
        class: &str,
        name: &str,
        signature: &str,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<Reply, &'static str> {
        if kind == 6 && name == "putAll" {
            let source_class = match (class, signature) {
                ("android/os/Bundle", "(Landroid/os/Bundle;)V") => "android/os/Bundle",
                (_, "(Landroid/os/PersistableBundle;)V") => "android/os/PersistableBundle",
                _ => return Ok(Reply::Unmatched),
            };
            return self.copy_extras(arg(0)?, class, source_class, false);
        }
        let Some(op) = Op::method(kind, name, signature) else {
            // Do not let the generic void fallback silently accept an object or
            // array write: a later snapshot would appear complete but lose data.
            if kind == 6
                && name.starts_with("put")
                && signature.starts_with("(Ljava/lang/String;")
                && signature.ends_with(")V")
            {
                return Ok(unsupported_value());
            }
            return Ok(Reply::Unmatched);
        };
        let receiver = self.object(self.receiver)?;
        let ty = std::str::from_utf8(&receiver.payload.name).map_err(|_| "invalid Bundle type")?;
        if !assignable(ty, class) {
            return Err("invalid Bundle receiver");
        }
        self.scalar_value(receiver.identity, &op, arg)
    }
    fn scalar_value(
        &self,
        id: u64,
        op: &Op,
        arg: impl Fn(usize) -> Result<u64, &'static str>,
    ) -> Result<Reply, &'static str> {
        let key = if matches!(op, Op::Size | Op::Empty | Op::Clear) {
            None
        } else {
            let handle = arg(0)?;
            if handle == 0 {
                None
            } else {
                Some(self.string(handle)?)
            }
        };
        let v = if matches!(op, Op::Put(_) | Op::Get(_, true)) {
            arg(1)?
        } else {
            0
        };
        let mut store = self
            .store
            .bundles
            .lock()
            .map_err(|_| "Bundle store unavailable")?;
        let result = match op {
            Op::Get(t, _) => t.get(store.read(id, key), v),
            Op::Put(t) => {
                store.set(id, key, t.pack(v));
                0
            }
            Op::Has => u64::from(store.read(id, key).is_some()),
            Op::Remove => {
                store.remove(id, key);
                0
            }
            Op::Size => store.0.get(&id).map_or(0, |f| f.len() as u64),
            Op::Empty => u64::from(store.0.get(&id).is_none_or(|f| f.len() == 0)),
            Op::Clear => {
                store.discard(id);
                0
            }
        };
        Ok(Reply::Bits(result))
    }
}
fn unsupported_value() -> Reply {
    Reply::Throw(
        "java/lang/UnsupportedOperationException",
        "unsupported extras value type",
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_keys_and_isolated_lifetimes() {
        let mut s = Bundles::default();
        let a = Some(&b""[..]);
        s.set(1, None, Scalar::Bool(false));
        s.set(1, a, Scalar::Int(u32::MAX));
        s.set(2, a, Scalar::Long(u64::MAX));
        assert_eq!(s.0[&1].len(), 2);
        assert_eq!(s.read(1, None), Some(Scalar::Bool(false)));
        assert_eq!(ValueType::Int.get(s.read(1, a), 2), u32::MAX as u64);
        assert_eq!(ValueType::Long.get(s.read(1, a), 19), 19);
        s.set(1, a, Scalar::Bool(true));
        s.remove(1, None);
        assert_eq!(s.0[&1].len(), 1);
        assert_eq!(ValueType::Bool.get(s.read(1, a), 0), 1);
        s.remove(1, a);
        assert!(!s.0.contains_key(&1));
        assert_eq!(s.read(2, a), Some(Scalar::Long(u64::MAX)));
        s.discard(2);
        assert!(s.0.is_empty());
    }
    #[test]
    fn same_dispatch_and_guest_va_list_as_native_calls() {
        use crate::jni::{
            arrays::Memory,
            handles::{Entry, GLOBAL_OBJECT, LOCAL_OBJECT},
            locals::Locals,
            members::{Key, Member},
            payload::{Payload, Store},
        };
        struct Mem([u8; 96]);
        impl Memory for Mem {
            fn read(&self, at: u64, out: &mut [u8]) -> bool {
                let Some(bytes) = self
                    .0
                    .get(at as usize..(at as usize).saturating_add(out.len()))
                else {
                    return false;
                };
                out.copy_from_slice(bytes);
                true
            }
            fn write(&self, _: u64, _: &[u8]) -> bool {
                false
            }
        }
        let mut mem = Mem([0; 96]);
        mem.0[8..16].copy_from_slice(&64u64.to_le_bytes()); // va_list.stack
        mem.0[64..72].copy_from_slice(&14u64.to_le_bytes()); // key handle
        mem.0[72..80].copy_from_slice(&999u64.to_le_bytes());
        let mut store = Store::default();
        for (kind, handle, identity, ty, txt) in [
            (LOCAL_OBJECT, 10, 10, "Landroid/os/Bundle;", ""),
            (GLOBAL_OBJECT, 11, 10, "Landroid/os/Bundle;", ""),
            (GLOBAL_OBJECT, 12, 12, "Landroid/os/PersistableBundle;", ""),
            (GLOBAL_OBJECT, 14, 14, "Ljava/lang/String;", "score"),
        ] {
            store
                .put(
                    kind,
                    handle,
                    Entry {
                        identity,
                        backend: 0,
                        payload: Payload {
                            method: 0,
                            name: ty.as_bytes().into(),
                        },
                    },
                    txt.as_bytes(),
                )
                .unwrap();
        }
        let mut locals = Locals::default();
        locals.track(1, 10);
        let call = |store: &Store, thread, receiver, kind, name: &str, signature: &str| {
            let member = Member {
                key: std::sync::Arc::new(Key {
                    class: 18,
                    name: name.as_bytes().into(),
                    signature: signature.as_bytes().into(),
                    is_static: false,
                }),
                class_name: b"android/os/BaseBundle".as_slice().into(),
                backend: 0,
            };
            match (Call {
                store,
                thread,
                locals: &locals,
                files: None,
                receiver,
                args: 8,
            })
            .run(&member, kind, &mem)?
            {
                Reply::Bits(bits) => Ok(bits),
                _ => Err("not handled"),
            }
        };
        assert!(call(&store, 2, 10, 6, "putInt", "(Ljava/lang/String;I)V").is_err());
        assert_eq!(
            call(&store, 1, 10, 6, "putInt", "(Ljava/lang/String;I)V"),
            Ok(0)
        );
        assert!(store.handles.remove(LOCAL_OBJECT, 10, false));
        assert!(!store.reclaim(10)); // global alias still holds the same state
        assert_eq!(
            call(&store, 2, 11, 1, "getInt", "(Ljava/lang/String;)I"),
            Ok(999)
        );
        assert_eq!(
            call(&store, 2, 12, 1, "getInt", "(Ljava/lang/String;)I"),
            Ok(0)
        );
        assert!(call(&store, 2, 14, 3, "containsKey", "(Ljava/lang/String;)Z").is_err());
        assert!(store.handles.remove(GLOBAL_OBJECT, 11, false));
        assert!(store.reclaim(10));
        assert!(store.bundles.lock().unwrap().0.is_empty());
    }
    #[test]
    fn intent_extras_are_owned_and_snapshots_are_independent() {
        use crate::jni::{
            handles::{Entry, GLOBAL_OBJECT},
            locals::Locals,
            payload::{Payload, Store},
        };
        let mut store = Store::default();
        for (id, ty) in [(1, "Landroid/content/Intent;"), (2, "Landroid/os/Bundle;")] {
            store
                .put(
                    GLOBAL_OBJECT,
                    id,
                    Entry {
                        identity: id,
                        backend: 0,
                        payload: Payload {
                            method: 0,
                            name: ty.as_bytes().into(),
                        },
                    },
                    b"",
                )
                .unwrap();
        }
        let locals = Locals::default();
        let call = Call {
            store: &store,
            thread: 1,
            locals: &locals,
            files: None,
            receiver: 1,
            args: 0,
        };
        let args = |i| match i {
            0 => Ok(0),
            1 => Ok(u64::MAX),
            _ => Err("invalid argument"),
        };
        assert!(matches!(
            call.intent_extras(0, "getExtras", "()Landroid/os/Bundle;", args),
            Ok(Reply::Bits(0))
        ));
        assert!(matches!(
            call.intent_extras(
                0,
                "putExtra",
                "(Ljava/lang/String;J)Landroid/content/Intent;",
                args
            ),
            Ok(Reply::LocalAlias(1))
        ));
        assert!(matches!(
            call.intent_extras(3, "hasExtra", "(Ljava/lang/String;)Z", args),
            Ok(Reply::Bits(1))
        ));
        assert!(matches!(
            call.intent_extras(2, "getLongExtra", "(Ljava/lang/String;J)J", |_| Ok(0)),
            Ok(Reply::Bits(u64::MAX))
        ));
        assert!(matches!(
            call.intent_extras(0, "getExtras", "()Landroid/os/Bundle;", args),
            Ok(Reply::ExtrasSnapshot(1))
        ));
        assert!(store.bundles.lock().unwrap().snapshot(1, 2));
        assert!(!store.bundles.lock().unwrap().snapshot(1, 2));
        assert!(matches!(
            call.intent_extras(6, "removeExtra", "(Ljava/lang/String;)V", args),
            Ok(Reply::Bits(0))
        ));
        assert!(matches!(
            call.intent_extras(0, "getExtras", "()Landroid/os/Bundle;", args),
            Ok(Reply::Bits(0))
        ));
        assert_eq!(
            store.bundles.lock().unwrap().read(2, None),
            Some(Scalar::Long(u64::MAX))
        );
        assert!(matches!(
            call.intent_extras(
                0,
                "putExtra",
                "(Ljava/lang/String;Ljava/io/Serializable;)Landroid/content/Intent;",
                args
            ),
            Ok(Reply::Throw("java/lang/UnsupportedOperationException", _))
        ));
        assert!(matches!(
            call.intent_extras(3, "getIntExtra", "(Ljava/lang/String;I)I", args),
            Ok(Reply::Unmatched)
        ));
    }
    #[test]
    fn collection_copy_is_owned_and_distinguishes_empty_from_absent() {
        let mut b = Bundles::default();
        let a = Some(&b"a"[..]);
        let k = Some(&b"b"[..]);
        b.set(1, None, Scalar::Bool(false));
        b.set(1, a, Scalar::Int(u32::MAX));
        b.set(2, a, Scalar::Long(u64::MAX));
        b.set(2, k, Scalar::Bool(true));
        b.transfer(2, 1, true, false);
        assert_eq!(b.read(2, a), Some(Scalar::Int(u32::MAX)));
        assert_eq!(b.read(2, k), Some(Scalar::Bool(true)));
        assert_eq!(b.read(2, None), Some(Scalar::Bool(false)));
        b.set(1, a, Scalar::Int(2));
        assert_ne!(b.read(1, a), b.read(2, a));
        b.transfer(2, 1, true, true);
        assert_eq!(b.read(2, a), Some(Scalar::Int(2)));
        assert_eq!(b.read(2, k), None);
        b.transfer(2, 2, false, true); // alias to the same Intent
        assert_eq!(b.0[&2].len(), 2);
        b.transfer(2, 900, false, false); // source Intent has no extras
        assert_eq!(b.0[&2].len(), 2);
        b.transfer(2, 900, false, true);
        assert!(!b.0.contains_key(&2));
        b.transfer(2, 900, true, false); // empty Bundle is present
        assert_eq!(b.0[&2].len(), 0);
        b.transfer(3, 2, false, true);
        b.discard(2);
        assert_eq!(b.0[&3].len(), 0);
    }
    #[test]
    fn exact_android_copy_descriptors_validate_source_before_mutating() {
        use crate::jni::{
            handles::{Entry, GLOBAL_OBJECT},
            locals::Locals,
            payload::{Payload, Store},
        };
        let mut store = Store::default();
        for (n, name) in [
            (1, "android/content/Intent"),
            (2, "android/os/Bundle"),
            (3, "android/os/PersistableBundle"),
        ] {
            store
                .put(
                    GLOBAL_OBJECT,
                    n,
                    Entry {
                        identity: n,
                        backend: 0,
                        payload: Payload {
                            method: 0,
                            name: name.as_bytes().into(),
                        },
                    },
                    b"",
                )
                .unwrap();
        }
        let locals = Locals::default();
        let intent = Call {
            store: &store,
            thread: 1,
            locals: &locals,
            files: None,
            receiver: 1,
            args: 0,
        };
        let bundle = Call {
            receiver: 2,
            ..intent
        };
        const B: &str = "(Landroid/os/Bundle;)Landroid/content/Intent;";
        const I: &str = "(Landroid/content/Intent;)Landroid/content/Intent;";
        const PB: &str = "(Landroid/os/PersistableBundle;)V";
        store
            .bundles
            .lock()
            .unwrap()
            .set(3, None, Scalar::Long(u64::MAX));
        assert!(matches!(
            bundle.bundle(6, "android/os/BaseBundle", "putAll", PB, |_| Ok(3)),
            Ok(Reply::Bits(0))
        ));
        assert!(matches!(
            intent.intent_extras(0, "putExtras", B, |_| Ok(2)),
            Ok(Reply::LocalAlias(1))
        ));
        assert!(matches!(
            intent.intent_extras(0, "replaceExtras", I, |_| Ok(0)),
            Ok(Reply::Throw("java/lang/NullPointerException", _))
        ));
        assert!(intent
            .intent_extras(0, "replaceExtras", B, |_| Ok(3))
            .is_err()); // sibling, not Bundle
        assert!(matches!(
            bundle.bundle(
                6,
                "android/os/Bundle",
                "putParcelable",
                "(Ljava/lang/String;Landroid/os/Parcelable;)V",
                |_| panic!("unsupported value must not be dereferenced")
            ),
            Ok(Reply::Throw("java/lang/UnsupportedOperationException", _))
        ));
        assert_eq!(
            store.bundles.lock().unwrap().read(1, None),
            Some(Scalar::Long(u64::MAX))
        );
        assert!(matches!(
            intent.intent_extras(0, "replaceExtras", B, |_| Ok(0)),
            Ok(Reply::LocalAlias(1))
        ));
        assert!(matches!(
            intent.intent_extras(0, "getExtras", "()Landroid/os/Bundle;", |_| Err("not used")),
            Ok(Reply::Bits(0))
        ));
    }
    #[test]
    fn rejects_wrong_kind_and_overloads() {
        assert!(Op::method(2, "getInt", "(Ljava/lang/String;)I").is_none());
        assert!(Op::method(6, "putLong", "(Ljava/lang/String;I)V").is_none());
        assert!(Op::method(6, "putString", "(Ljava/lang/String;Ljava/lang/String;)V").is_none());
        assert!(!class("unrelated/Bundle"));
    }
}
