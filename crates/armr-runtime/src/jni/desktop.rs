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
    owner: Option<ThreadId>,
}
#[derive(Clone, Copy)]
pub struct Method {
    pub raw: usize,
    pub declaring: usize,
    pub is_static: bool,
    call: Option<Return>,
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
        }
    }
}
pub struct Registry {
    creator: ThreadId,
    next: u64,
    refs: HashMap<u64, Reference>,
    methods: HashMap<u64, Method>,
    attached: HashSet<ThreadId>,
}
impl Registry {
    pub fn new() -> Self {
        Self {
            creator: thread::current().id(),
            next: 1,
            refs: HashMap::new(),
            methods: HashMap::new(),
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
        if self.counts() != [0; 3] {
            return Err("desktop JVM still owns references, methods or worker threads");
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
        if raw == 0 {
            return Ok(0);
        }
        let id = self.issue()?;
        self.refs.insert(
            id,
            Reference {
                raw,
                class,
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
    pub fn remove(&mut self, id: u64, global: bool) -> Result<Reference> {
        let r = self.get(id)?;
        if global != r.owner.is_none() {
            return Err("desktop JVM reference kind mismatch");
        }
        self.refs.remove(&id);
        Ok(r)
    }
    pub fn add_method(&mut self, method: Method) -> Result<u64> {
        let id = self.issue()?;
        self.methods.insert(id, method);
        Ok(id)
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
