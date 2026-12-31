//! Host JNI tokens are separate from guest addresses. Only global references
//! and method IDs may cross threads. JVM pointers stay in the ABI module.
use armr_jni::abi::method_signature;
use std::{
    collections::{HashMap, HashSet},
    thread::{self, ThreadId},
};
pub type Result<T> = std::result::Result<T, &'static str>;
#[derive(Clone, Copy)]
pub struct Reference {
    pub raw: usize,
    pub class: bool,
    pub weak: bool,
    owner: Option<ThreadId>,
}
#[derive(Clone, Copy)]
pub struct Method {
    pub raw: usize,
    pub declaring: usize,
    pub is_static: bool,
    call: Option<Return>,
    ctor: Option<&'static str>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Return {
    Object,
    Void,
}
impl Method {
    pub fn new(raw: usize, declaring: usize, is_static: bool, sig: &str) -> Self {
        let call = method_signature(sig, is_static)
            .ok()
            .filter(|s| s.parameters.is_empty())
            .and_then(|s| match s.returns.as_bytes().first() {
                Some(b'L' | b'[') => Some(Return::Object),
                Some(b'V') if !is_static => Some(Return::Void),
                _ => None,
            });
        Self {
            raw,
            declaring,
            is_static,
            call,
            ctor: None,
        }
    }
}
impl Method {
    // Record the JVM signature at GetMethodID, not from a later guest call.
    pub fn with_name(mut self, name: &[u8], signature: &str) -> Self {
        if name == b"<init>" {
            // Constructors must never be treated as ordinary CallVoidMethod targets.
            self.call = None;
            if !self.is_static {
                self.ctor = [
                    "()V", "(Z)V", "(B)V", "(C)V", "(S)V", "(I)V", "(J)V", "(F)V", "(D)V",
                    "(IFJD)V",
                ]
                .into_iter()
                .find(|s| *s == signature);
            }
        }
        self
    }
}
/// Real JVM field metadata, not a guest application class-table guess.
/// The declaring class and (for references) field type each retain a JVM
/// global reference until the guest member ID is retired.
#[derive(Clone, Copy)]
pub struct Field {
    pub raw: usize,
    pub declaring: usize,
    pub reference_type: usize,
    pub kind: u32,
    pub is_static: bool,
    pub writable: bool,
}
pub struct Registry {
    creator: ThreadId,
    next: u64,
    refs: HashMap<u64, Reference>,
    methods: HashMap<u64, Method>,
    fields: HashMap<u64, Field>,
    attached: HashSet<ThreadId>,
}
impl Registry {
    pub fn new() -> Self {
        Self {
            creator: thread::current().id(),
            next: 1,
            refs: HashMap::new(),
            methods: HashMap::new(),
            fields: HashMap::new(),
            attached: HashSet::new(),
        }
    }
    pub fn counts(&self) -> [usize; 3] {
        [self.refs.len(), self.methods.len(), self.attached.len()]
    }
    pub fn shutdown(&self) -> Result<()> {
        if self.creator != thread::current().id() {
            return Err("desktop JVM must be shut down by its owner thread");
        }
        if self.counts() != [0; 3] || !self.fields.is_empty() {
            return Err("desktop JVM still owns references, fields, methods or worker threads");
        }
        Ok(())
    }
    pub fn attached(&mut self) {
        self.attached.insert(thread::current().id());
    }
    pub fn should_detach(&self) -> Result<bool> {
        let id = thread::current().id();
        if self.refs.values().any(|r| r.owner == Some(id)) {
            return Err("desktop JVM thread still owns local references");
        }
        Ok(self.attached.contains(&id))
    }
    pub fn detached(&mut self) {
        self.attached.remove(&thread::current().id());
    }
    fn issue(&mut self) -> Result<u64> {
        let id = self.next;
        self.next = id.checked_add(1).ok_or("JVM handle space exhausted")?;
        Ok(id)
    }
    pub fn insert(&mut self, raw: usize, class: bool, global: bool) -> Result<u64> {
        self.insert_ref(raw, class, global, false)
    }
    pub fn insert_ref(&mut self, raw: usize, class: bool, global: bool, weak: bool) -> Result<u64> {
        if raw == 0 {
            return Ok(0);
        }
        let id = self.issue()?;
        self.refs.insert(
            id,
            Reference {
                raw,
                class,
                weak,
                owner: (!global).then(|| thread::current().id()),
            },
        );
        Ok(id)
    }
    pub fn get(&self, id: u64) -> Result<Reference> {
        self.refs
            .get(&id)
            .copied()
            .filter(|r| r.owner.is_none_or(|owner| owner == thread::current().id()))
            .ok_or("desktop JVM reference token is invalid for this thread")
    }
    pub fn strong(&self, id: u64) -> Result<Reference> {
        let reference = self.get(id)?;
        if reference.weak {
            return Err("promote a weak reference before using it as a receiver");
        }
        Ok(reference)
    }
    pub fn remove(&mut self, id: u64, global: bool) -> Result<Reference> {
        let r = self.get(id)?;
        if global != r.owner.is_none() {
            return Err("desktop JVM reference kind mismatch");
        }
        self.refs.remove(&id);
        Ok(r)
    }
    pub fn field_count(&self) -> usize {
        self.fields.len()
    }
    pub fn add_field(&mut self, field: Field) -> Result<u64> {
        if self.fields.len() >= 16384 {
            return Err("desktop JVM field registry exhausted");
        }
        self.fields
            .try_reserve(1)
            .map_err(|_| "desktop JVM field allocation failed")?;
        let id = self.issue()?;
        self.fields.insert(id, field);
        Ok(id)
    }
    pub fn reflected_field(&self, id: u64) -> Result<Field> {
        self.fields
            .get(&id)
            .copied()
            .ok_or("invalid desktop JVM field token")
    }
    pub fn reflected_method(&self, id: u64) -> Result<Method> {
        self.methods
            .get(&id)
            .copied()
            .ok_or("invalid desktop JVM method token")
    }
    pub fn field(&self, id: u64, is_static: bool, kind: u32, write: bool) -> Result<Field> {
        self.fields
            .get(&id)
            .copied()
            .filter(|f| f.is_static == is_static && f.kind == kind && (!write || f.writable))
            .ok_or("invalid desktop JVM field, descriptor, staticness or immutable write")
    }
    pub fn remove_field(&mut self, id: u64) -> Result<Field> {
        self.fields
            .remove(&id)
            .ok_or("invalid desktop JVM field token")
    }
    pub fn add_method(&mut self, method: Method) -> Result<u64> {
        let id = self.issue()?;
        self.methods.insert(id, method);
        Ok(id)
    }
    pub fn constructor(&self, id: u64) -> Result<(Method, &'static str)> {
        let method = self
            .methods
            .get(&id)
            .copied()
            .ok_or("unknown JVM constructor token")?;
        Ok((
            method,
            method
                .ctor
                .ok_or("unsupported JVM constructor or overload")?,
        ))
    }
    pub fn method(&self, id: u64, is_static: bool, ret: Return) -> Result<Method> {
        self.methods
            .get(&id)
            .copied()
            .filter(|m| m.is_static == is_static && m.call == Some(ret))
            .ok_or("invalid desktop JVM method token or call signature")
    }
    pub fn remove_method(&mut self, id: u64) -> Result<Method> {
        self.methods
            .remove(&id)
            .ok_or("invalid desktop JVM method token")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_and_global_lifetimes() {
        let mut r = Registry::new();
        let l = r.insert(42, false, false).unwrap();
        let g = r.insert(43, false, true).unwrap();
        assert!(r.remove(g, false).is_err());
        assert!(r.should_detach().is_err());
        thread::scope(|s| {
            s.spawn(|| {
                assert!(r.get(l).is_err());
                assert_eq!(r.get(g).unwrap().raw, 43);
                r.attached();
                assert!(r.should_detach().unwrap());
                r.detached();
                assert!(r.remove(l, false).is_err());
            })
            .join()
            .unwrap()
        });
        r.remove(l, false).unwrap();
        assert!(!r.should_detach().unwrap());
        assert!(r.shutdown().is_err());
        r.remove(g, true).unwrap();
        assert!(r.shutdown().is_ok());
        thread::scope(|s| s.spawn(|| assert!(r.shutdown().is_err())).join().unwrap());
    }
    #[test]
    fn method_tokens_enforce_call_shape() {
        let mut r = Registry::new();
        for (sig, expected) in [
            ("()V", Some(Return::Void)),
            ("()[I", Some(Return::Object)),
            ("(I)V", None),
            ("()I", None),
        ] {
            let id = r.add_method(Method::new(11, 22, false, sig)).unwrap();
            for ret in [Return::Void, Return::Object] {
                assert_eq!(r.method(id, false, ret).is_ok(), expected == Some(ret));
                assert!(r.method(id, true, ret).is_err());
            }
            assert_eq!(r.remove_method(id).unwrap().declaring, 22);
            assert!(r.remove_method(id).is_err());
        }
    }
}

#[test]
fn method_id_must_be_a_supported_nonstatic_constructor() {
    let mut registry = Registry::new();
    for (name, sig, static_, usable) in [
        ("<init>", "()V", false, true),
        ("<init>", "(IFJD)V", false, true),
        ("<init>", "(F)V", false, true),
        ("other", "()V", false, false),
        ("<init>", "(Ljava/lang/Object;)V", false, false),
        ("<init>", "()I", false, false),
        ("<init>", "()V", true, false),
    ] {
        let id = registry
            .add_method(Method::new(42, 24, static_, sig).with_name(name.as_bytes(), sig))
            .unwrap();
        assert_eq!(registry.constructor(id).is_ok(), usable);
        if name == "<init>" {
            assert!(registry.method(id, false, Return::Void).is_err());
        }
    }
}
