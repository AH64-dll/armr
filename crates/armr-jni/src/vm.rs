//! Session-local JNI object model. The runtime must identify an attached
//! guest thread with a stable token and provide it for every dispatch. A
//! guest cannot choose another thread's token. Handles are never pointers.
use crate::text::{JavaString, TextError};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub const JNI_VERSION: u32 = 0x10006;
const MAX_FRAMES: usize = 1024;
const MAX_REFS: usize = 65536;
const MAX_THREADS: usize = 1024;
const MAX_CLASSES: usize = 4096;

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct ThreadKey(pub u64);
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Env(u64);
impl Env {
    pub fn raw(self) -> u64 {
        self.0
    }
    pub fn from_raw(v: u64) -> Self {
        Self(v)
    }
}
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub struct Ref(u64);
impl Ref {
    pub const NULL: Self = Self(0);
    pub fn raw(self) -> u64 {
        self.0
    }
    pub fn from_raw(v: u64) -> Self {
        Self(v)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Detached,
    WrongEnvironment,
    InvalidRef,
    WrongThread,
    WrongKind,
    PendingException,
    Capacity,
    NoFrame,
    Text(TextError),
    UnsupportedVersion,
    InvalidClass,
    InvalidRange,
}
impl From<TextError> for Error {
    fn from(e: TextError) -> Self {
        Self::Text(e)
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);
fn fresh() -> Result<u64, Error> {
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
        .map_err(|_| Error::Capacity)
}
#[derive(Debug)]
enum Object {
    Class(String),
    Text(JavaString),
    Throwable(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Global,
}
struct Entry {
    value: Arc<Object>,
    owner: Option<ThreadKey>,
    depth: usize,
}
struct ThreadState {
    env: Env,
    depth: usize,
    pending: Option<Arc<Object>>,
}
#[derive(Default)]
pub struct Vm {
    threads: HashMap<ThreadKey, ThreadState>,
    refs: HashMap<Ref, Entry>,
    classes: HashMap<String, Arc<Object>>,
}

impl Vm {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn attach(&mut self, thread: ThreadKey) -> Result<Env, Error> {
        if let Some(s) = self.threads.get(&thread) {
            return Ok(s.env);
        }
        if self.threads.len() >= MAX_THREADS {
            return Err(Error::Capacity);
        }
        let env = Env(fresh()?);
        self.threads.insert(
            thread,
            ThreadState {
                env,
                depth: 0,
                pending: None,
            },
        );
        Ok(env)
    }
    pub fn get_env(&self, t: ThreadKey, version: u32) -> Result<Env, Error> {
        match version {
            0x10001 | 0x10002 | 0x10004 | JNI_VERSION => (),
            _ => return Err(Error::UnsupportedVersion),
        }
        Ok(self.threads.get(&t).ok_or(Error::Detached)?.env)
    }
    fn state(&self, t: ThreadKey, e: Env) -> Result<&ThreadState, Error> {
        let state = self.threads.get(&t).ok_or(Error::Detached)?;
        if state.env != e {
            return Err(Error::WrongEnvironment);
        }
        Ok(state)
    }
    fn ready(&self, t: ThreadKey, e: Env) -> Result<(), Error> {
        if self.state(t, e)?.pending.is_some() {
            Err(Error::PendingException)
        } else {
            Ok(())
        }
    }
    pub fn detach(&mut self, t: ThreadKey, e: Env) -> Result<(), Error> {
        self.state(t, e)?;
        self.refs.retain(|_, r| r.owner != Some(t));
        self.threads.remove(&t);
        Ok(())
    }
    fn resolve(&self, t: ThreadKey, r: Ref) -> Result<Option<&Entry>, Error> {
        if r == Ref::NULL {
            return Ok(None);
        }
        let entry = self.refs.get(&r).ok_or(Error::InvalidRef)?;
        if entry.owner.is_some_and(|owner| owner != t) {
            return Err(Error::WrongThread);
        }
        Ok(Some(entry))
    }
    fn object(&self, t: ThreadKey, r: Ref) -> Result<Arc<Object>, Error> {
        Ok(self.resolve(t, r)?.ok_or(Error::InvalidRef)?.value.clone())
    }
    fn store(
        &mut self,
        value: Arc<Object>,
        owner: Option<ThreadKey>,
        depth: usize,
    ) -> Result<Ref, Error> {
        if self.refs.len() >= MAX_REFS {
            return Err(Error::Capacity);
        }
        let token = Ref(fresh()?);
        self.refs.insert(
            token,
            Entry {
                value,
                owner,
                depth,
            },
        );
        Ok(token)
    }
    fn local(&mut self, t: ThreadKey, e: Env, obj: Arc<Object>) -> Result<Ref, Error> {
        let depth = self.state(t, e)?.depth;
        self.store(obj, Some(t), depth)
    }
    pub fn new_local(&mut self, t: ThreadKey, e: Env, source: Ref) -> Result<Ref, Error> {
        self.ready(t, e)?;
        if source == Ref::NULL {
            return Ok(source);
        }
        let obj = self.object(t, source)?;
        self.local(t, e, obj)
    }
    pub fn new_global(&mut self, t: ThreadKey, e: Env, source: Ref) -> Result<Ref, Error> {
        self.ready(t, e)?;
        if source == Ref::NULL {
            return Ok(source);
        }
        let obj = self.object(t, source)?;
        self.store(obj, None, 0)
    }
    pub fn delete(
        &mut self,
        t: ThreadKey,
        e: Env,
        reference: Ref,
        kind: RefKind,
    ) -> Result<(), Error> {
        self.state(t, e)?;
        if let Some(entry) = self.resolve(t, reference)? {
            if (kind == RefKind::Local) != entry.owner.is_some() {
                return Err(Error::WrongKind);
            }
            self.refs.remove(&reference);
        }
        Ok(())
    }
    pub fn same(&self, t: ThreadKey, e: Env, a: Ref, b: Ref) -> Result<bool, Error> {
        self.ready(t, e)?;
        Ok(match (self.resolve(t, a)?, self.resolve(t, b)?) {
            (Some(x), Some(y)) => Arc::ptr_eq(&x.value, &y.value),
            (None, None) => true,
            _ => false,
        })
    }
    /// Host registers only explicitly implemented classes before lookup.
    /// Do not automatically create a class/service simply because the guest asked.
    pub fn register_class(&mut self, name: &str) -> Result<(), Error> {
        if name.len() > 1024
            || name.split('/').any(|part| {
                part.is_empty() || part.bytes().any(|b| matches!(b, b';' | b'[' | b'.' | 0))
            })
        {
            return Err(Error::InvalidClass);
        }
        if self.classes.contains_key(name) {
            return Ok(());
        }
        if self.classes.len() >= MAX_CLASSES {
            return Err(Error::Capacity);
        }
        self.classes
            .insert(name.to_owned(), Arc::new(Object::Class(name.to_owned())));
        Ok(())
    }
    pub fn find_class(&mut self, t: ThreadKey, e: Env, name: &str) -> Result<Ref, Error> {
        self.ready(t, e)?;
        if let Some(class) = self.classes.get(name).cloned() {
            self.local(t, e, class)
        } else {
            self.throw_new(t, e, "java/lang/NoClassDefFoundError")?;
            Ok(Ref::NULL)
        }
    }
    pub fn class_name(&self, t: ThreadKey, e: Env, r: Ref) -> Result<&str, Error> {
        self.ready(t, e)?;
        match self.resolve(t, r)?.ok_or(Error::InvalidRef)?.value.as_ref() {
            Object::Class(n) => Ok(n),
            _ => Err(Error::WrongKind),
        }
    }
    pub fn new_string(&mut self, t: ThreadKey, e: Env, value: JavaString) -> Result<Ref, Error> {
        self.ready(t, e)?;
        self.local(t, e, Arc::new(Object::Text(value)))
    }
    pub fn string(&self, t: ThreadKey, e: Env, r: Ref) -> Result<&JavaString, Error> {
        self.ready(t, e)?;
        match self.resolve(t, r)?.ok_or(Error::InvalidRef)?.value.as_ref() {
            Object::Text(v) => Ok(v),
            _ => Err(Error::WrongKind),
        }
    }
    pub fn push_frame(&mut self, t: ThreadKey, e: Env, capacity: i32) -> Result<(), Error> {
        let s = self.state(t, e)?;
        let cap = usize::try_from(capacity).map_err(|_| Error::Capacity)?;
        if s.depth >= MAX_FRAMES || cap > MAX_REFS - self.refs.len() {
            return Err(Error::Capacity);
        }
        self.threads.get_mut(&t).expect("checked").depth += 1;
        Ok(())
    }
    pub fn pop_frame(&mut self, t: ThreadKey, e: Env, keep: Ref) -> Result<Ref, Error> {
        let depth = self.state(t, e)?.depth;
        if depth == 0 {
            return Err(Error::NoFrame);
        }
        // Resolve before modifying anything. The survivor is a *new* local.
        let obj = self.resolve(t, keep)?.map(|r| r.value.clone());
        let survivor = if obj.is_some() {
            if self.refs.len() >= MAX_REFS
                && !self
                    .refs
                    .values()
                    .any(|r| r.owner == Some(t) && r.depth == depth)
            {
                return Err(Error::Capacity);
            }
            Ref(fresh()?)
        } else {
            Ref::NULL
        };
        self.refs
            .retain(|_, r| !(r.owner == Some(t) && r.depth == depth));
        self.threads.get_mut(&t).expect("checked").depth -= 1;
        if let Some(value) = obj {
            self.refs.insert(
                survivor,
                Entry {
                    value,
                    owner: Some(t),
                    depth: depth - 1,
                },
            );
        }
        Ok(survivor)
    }
    pub fn throw_new(&mut self, t: ThreadKey, e: Env, class_name: &str) -> Result<(), Error> {
        self.ready(t, e)?;
        if class_name.is_empty() || class_name.len() > 1024 {
            return Err(Error::InvalidClass);
        }
        self.threads.get_mut(&t).expect("checked").pending =
            Some(Arc::new(Object::Throwable(class_name.into())));
        Ok(())
    }
    pub fn exception(&self, t: ThreadKey, e: Env) -> Result<Option<&str>, Error> {
        Ok(self.state(t, e)?.pending.as_deref().and_then(|v| match v {
            Object::Throwable(c) => Some(c.as_str()),
            _ => None,
        }))
    }
    pub fn exception_occurred(&mut self, t: ThreadKey, e: Env) -> Result<Ref, Error> {
        match self.state(t, e)?.pending.clone() {
            Some(obj) => self.local(t, e, obj),
            None => Ok(Ref::NULL),
        }
    }
    pub fn exception_clear(&mut self, t: ThreadKey, e: Env) -> Result<(), Error> {
        self.state(t, e)?;
        self.threads.get_mut(&t).expect("checked").pending = None;
        Ok(())
    }
    pub fn reference_count(&self) -> usize {
        self.refs.len()
    }
}
