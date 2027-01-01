//! Session-local JNI object model. The runtime must identify an attached
//! guest thread with a stable token and provide it for every dispatch. A
//! guest cannot choose another thread's token. Handles are never pointers.
mod asset_stream;
mod object_array;
use crate::array::{Array, Element};
use crate::text::{JavaString, TextError};
pub use asset_stream::{AssetError, AssetOp, AssetSession, MAX_ASSET_STREAMS};
use object_array::{component_name, ObjectArray};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

pub const JNI_VERSION: u32 = 0x10006;
/// Android ART's library initialization contract (distinct from GetEnv,
/// which accepts JNI 1.1 for historical callers). Guest jint is 32 bits.
pub const fn supported_library_version(version: u32) -> bool {
    matches!(version, 0x0001_0002 | 0x0001_0004 | JNI_VERSION)
}
const MAX_FRAMES: usize = 1024;
const MAX_REFS: usize = 65536;
const MAX_THREADS: usize = 1024;
const MAX_CLASSES: usize = 4096;
/// Actual backing capacity across strings and Throwable messages retained by any owner.
pub const MAX_RETAINED_TEXT_BYTES: usize = 8 * 1024 * 1024;
#[derive(Debug)]
struct RetainedText {
    value: JavaString,
    charge: usize,
    budget: Arc<AtomicUsize>,
}
impl RetainedText {
    fn new(value: JavaString, budget: Arc<AtomicUsize>) -> Result<Self, Error> {
        let charge = value.storage_bytes();
        budget
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(charge)
                    .filter(|v| *v <= MAX_RETAINED_TEXT_BYTES)
            })
            .map_err(|_| Error::Capacity)?;
        Ok(Self {
            value,
            charge,
            budget,
        })
    }
}
impl Drop for RetainedText {
    fn drop(&mut self) {
        self.budget.fetch_sub(self.charge, Ordering::Relaxed);
    }
}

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
    UnsupportedReferenceGraph,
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
pub(crate) fn fresh() -> Result<u64, Error> {
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
        .map_err(|_| Error::Capacity)
}
#[derive(Debug)]
enum Object {
    Class(String),
    Instance(String),
    OwnedInstance(String),
    /// Identity-only pin for the borrowed managed heap; no VM element storage.
    OwnedArray(String),
    Text(RetainedText),
    Throwable {
        class: String,
        message: Option<RetainedText>,
    },
    Array(Array),
    Objects(ObjectArray),
    Stream(asset_stream::Stream),
}
impl Object {
    fn java_type(&self) -> &str {
        match self {
            Self::Class(_) => "java/lang/Class",
            Self::Instance(n)
            | Self::OwnedInstance(n)
            | Self::OwnedArray(n)
            | Self::Throwable { class: n, .. } => n,
            Self::Text(_) => "java/lang/String",
            Self::Array(a) => a.descriptor(),
            Self::Objects(a) => a.class(),
            Self::Stream(_) => "java/io/InputStream",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Identity(Arc<Object>);
impl Identity {
    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
/// Host-retained identity for an admitted managed object. No JNI reference
/// token is exposed until localized inside the current native frame.
pub struct OwnedInstanceIdentity {
    env: Env,
    object: Arc<Object>,
}
/// Exact managed reference array identity, distinct from VM-owned object arrays.
pub struct OwnedArrayIdentity {
    env: Env,
    object: Arc<Object>,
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
#[derive(Default)]
struct Frame {
    guarantee: usize,
    live: usize,
}
impl Frame {
    fn reserved(&self) -> usize {
        self.guarantee.saturating_sub(self.live)
    }
}
struct ThreadState {
    env: Env,
    frames: Vec<Frame>,
    native_floor: Option<usize>,
    pending: Option<Arc<Object>>,
}
#[derive(Default)]
pub struct Vm {
    threads: HashMap<ThreadKey, ThreadState>,
    refs: HashMap<Ref, Entry>,
    classes: HashMap<String, Arc<Object>>,
    reserved: usize,
    array_bytes: Arc<AtomicUsize>,
    object_slots: Arc<AtomicUsize>,
    text_bytes: Arc<AtomicUsize>,
    stream_slots: Arc<AtomicUsize>,
}

/// Core built-in Java exception families supported in this model. We do not
/// infer type from a class-name suffix or instantiate guest-supplied classes.
pub const THROWABLE_CLASSES: &[&str] = &[
    "java/lang/Throwable",
    "java/lang/Exception",
    "java/io/IOException",
    "java/io/FileNotFoundException",
    "java/lang/RuntimeException",
    "java/lang/ArrayStoreException",
    "java/lang/NegativeArraySizeException",
    "java/lang/IndexOutOfBoundsException",
    "java/lang/ArrayIndexOutOfBoundsException",
    "java/lang/VirtualMachineError",
    "java/lang/OutOfMemoryError",
    "java/lang/IllegalStateException",
    "java/lang/IllegalArgumentException",
    "java/lang/NullPointerException",
    "java/lang/Error",
    "java/lang/LinkageError",
    "java/lang/NoClassDefFoundError",
    "java/lang/IncompatibleClassChangeError",
    "java/lang/NoSuchMethodError",
];
fn modeled_assignable(actual: &str, want: &str) -> bool {
    if want == "java/lang/Object" {
        return true;
    }
    if actual.starts_with('[') && want.starts_with('[') && actual != want {
        return match (component_name(actual), component_name(want)) {
            (Some(a), Some(w)) => modeled_assignable(a, w),
            _ => false,
        };
    }
    let mut n = actual;
    loop {
        if n == want {
            return true;
        }
        n = match n {
            "android/app/NativeActivity" => "android/app/Activity",
            "android/app/Activity" => "android/view/ContextThemeWrapper",
            "android/view/ContextThemeWrapper" => "android/content/ContextWrapper",
            "android/content/ContextWrapper" => "android/content/Context",
            "java/lang/ArrayIndexOutOfBoundsException" => "java/lang/IndexOutOfBoundsException",
            "java/lang/OutOfMemoryError" => "java/lang/VirtualMachineError",
            "java/lang/VirtualMachineError" => "java/lang/Error",
            "java/lang/ArrayStoreException"
            | "java/lang/NegativeArraySizeException"
            | "java/lang/IndexOutOfBoundsException"
            | "java/lang/IllegalStateException"
            | "java/lang/IllegalArgumentException"
            | "java/lang/NullPointerException" => "java/lang/RuntimeException",
            "java/io/FileNotFoundException" => "java/io/IOException",
            "java/io/IOException" | "java/lang/RuntimeException" => "java/lang/Exception",
            "java/lang/NoSuchMethodError" => "java/lang/IncompatibleClassChangeError",
            "java/lang/NoClassDefFoundError" | "java/lang/IncompatibleClassChangeError" => {
                "java/lang/LinkageError"
            }
            "java/lang/LinkageError" => "java/lang/Error",
            "java/lang/Error" | "java/lang/Exception" => "java/lang/Throwable",
            _ => return false,
        };
    }
}
impl Vm {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn attach(&mut self, thread: ThreadKey) -> Result<Env, Error> {
        if let Some(s) = self.threads.get(&thread) {
            return Ok(s.env);
        }
        if self.threads.len() >= MAX_THREADS || self.available() < 16 {
            return Err(Error::Capacity);
        }
        let env = Env(fresh()?);
        self.reserved += 16;
        self.threads.insert(
            thread,
            ThreadState {
                env,
                frames: vec![Frame {
                    guarantee: 16,
                    live: 0,
                }],
                pending: None,
                native_floor: None,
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
        let old = self.threads.remove(&t).expect("checked");
        self.reserved -= old.frames.iter().map(Frame::reserved).sum::<usize>();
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
    fn available(&self) -> usize {
        MAX_REFS - self.refs.len() - self.reserved
    }
    fn store(
        &mut self,
        value: Arc<Object>,
        owner: Option<ThreadKey>,
        depth: usize,
    ) -> Result<Ref, Error> {
        // An owned managed identity is only a temporary guest local. Even a
        // future caller bypassing the scoped dispatcher cannot globalize it
        // or publish it into an outer reference frame.
        if matches!(&*value, Object::OwnedInstance(_) | Object::OwnedArray(_))
            && owner
                .and_then(|t| self.threads.get(&t)?.native_floor)
                .is_none_or(|floor| depth < floor)
        {
            return Err(Error::UnsupportedReferenceGraph);
        }
        let promised = owner.is_some_and(|t| self.threads[&t].frames[depth].reserved() > 0);
        if !promised && self.available() == 0 {
            return Err(Error::Capacity);
        }
        let token = Ref(fresh()?);
        self.insert_ref(token, value, owner, depth);
        Ok(token)
    }
    fn insert_ref(
        &mut self,
        token: Ref,
        value: Arc<Object>,
        owner: Option<ThreadKey>,
        depth: usize,
    ) {
        if let Some(t) = owner {
            let frame = &mut self.threads.get_mut(&t).expect("checked").frames[depth];
            if frame.reserved() > 0 {
                self.reserved -= 1;
            }
            frame.live += 1;
        }
        self.refs.insert(
            token,
            Entry {
                value,
                owner,
                depth,
            },
        );
    }
    fn local(&mut self, t: ThreadKey, e: Env, obj: Arc<Object>) -> Result<Ref, Error> {
        let depth = self.state(t, e)?.frames.len() - 1;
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
            if let Some(owner) = entry.owner {
                let depth = entry.depth;
                let frame = &mut self.threads.get_mut(&owner).expect("checked").frames[depth];
                if frame.live <= frame.guarantee {
                    self.reserved += 1;
                }
                frame.live -= 1;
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
        let valid_array = component_name(name).is_some_and(|c| self.classes.contains_key(c));
        if name.len() > 1024
            || !matches!(name, "[B" | "[I" | "[J")
                && !valid_array
                && name
                    .split('/')
                    .any(|p| p.is_empty() || p.bytes().any(|b| matches!(b, b';' | b'[' | b'.' | 0)))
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
        if component_name(name).is_some_and(|c| self.classes.contains_key(c))
            && !self.classes.contains_key(name)
        {
            self.register_class(name)?;
        }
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
    /// Host-side factory for a class it has actually registered/implemented.
    /// No guest JNI operation automatically fabricates a service instance.
    pub fn create_instance(&mut self, t: ThreadKey, e: Env, name: &str) -> Result<Ref, Error> {
        self.ready(t, e)?;
        if name.starts_with('[') || !self.classes.contains_key(name) {
            return Err(Error::InvalidClass);
        }
        self.local(t, e, Arc::new(Object::Instance(name.to_owned())))
    }
    pub fn owned_instance_identity(
        &self,
        t: ThreadKey,
        e: Env,
        name: &str,
    ) -> Result<OwnedInstanceIdentity, Error> {
        self.ready(t, e)?;
        if name.starts_with('[') || !self.classes.contains_key(name) {
            return Err(Error::InvalidClass);
        }
        Ok(OwnedInstanceIdentity {
            env: e,
            object: Arc::new(Object::OwnedInstance(name.to_owned())),
        })
    }
    pub fn localize_owned_instance(
        &mut self,
        t: ThreadKey,
        e: Env,
        identity: &OwnedInstanceIdentity,
        name: &str,
    ) -> Result<Ref, Error> {
        self.ready(t, e)?;
        if self.state(t, e)?.native_floor.is_none() {
            return Err(Error::NoFrame);
        }
        if identity.env != e {
            return Err(Error::WrongEnvironment);
        }
        if !matches!(identity.object.as_ref(), Object::OwnedInstance(n) if n == name)
            || !self.classes.contains_key(name)
        {
            return Err(Error::InvalidClass);
        }
        self.local(t, e, identity.object.clone())
    }
    /// Only an exact registered component can receive a host-retained identity.
    /// No element data or address is copied into this VM.
    pub fn owned_array_identity(
        &self,
        t: ThreadKey,
        e: Env,
        component: &str,
    ) -> Result<OwnedArrayIdentity, Error> {
        self.ready(t, e)?;
        self.state(t, e)?.native_floor.ok_or(Error::NoFrame)?;
        let name = format!("[L{component};");
        if component.starts_with('[')
            || component_name(&name) != Some(component)
            || !self.classes.contains_key(component)
            || !self.classes.contains_key(&name)
        {
            return Err(Error::InvalidClass);
        }
        Ok(OwnedArrayIdentity {
            env: e,
            object: Arc::new(Object::OwnedArray(name)),
        })
    }
    pub fn localize_owned_array(
        &mut self,
        t: ThreadKey,
        e: Env,
        identity: &OwnedArrayIdentity,
        component: &str,
    ) -> Result<Ref, Error> {
        self.ready(t, e)?;
        self.state(t, e)?.native_floor.ok_or(Error::NoFrame)?;
        if identity.env != e {
            return Err(Error::WrongEnvironment);
        }
        let name = format!("[L{component};");
        if !matches!(identity.object.as_ref(),Object::OwnedArray(n) if n==&name)
            || !self.classes.contains_key(component)
            || !self.classes.contains_key(&name)
        {
            return Err(Error::InvalidClass);
        }
        self.local(t, e, identity.object.clone())
    }
    pub fn current_native_array_matches(
        &self,
        t: ThreadKey,
        e: Env,
        reference: Ref,
        identity: &OwnedArrayIdentity,
        component: &str,
    ) -> Result<bool, Error> {
        self.ready(t, e)?;
        let state = self.state(t, e)?;
        let floor = state.native_floor.ok_or(Error::NoFrame)?;
        if identity.env != e {
            return Err(Error::WrongEnvironment);
        }
        let name = format!("[L{component};");
        if !matches!(identity.object.as_ref(),Object::OwnedArray(n) if n==&name)
            || !self.classes.contains_key(component)
            || !self.classes.contains_key(&name)
        {
            return Err(Error::InvalidClass);
        }
        if reference == Ref::NULL {
            return Ok(false);
        }
        let entry = self.resolve(t, reference)?.ok_or(Error::InvalidRef)?;
        if entry.owner != Some(t) || entry.depth < floor || entry.depth >= state.frames.len() {
            return Err(Error::WrongKind);
        }
        Ok(Arc::ptr_eq(&entry.value, &identity.object))
    }
    /// Native member IDs share the monotonic token namespace with references;
    /// not a reference and never a guest address. Retention/lookup belongs to
    /// the exact declared member catalog of a live native session.
    pub fn current_native_member_token(&self, t: ThreadKey, e: Env) -> Result<u64, Error> {
        self.ready(t, e)?;
        self.state(t, e)?.native_floor.ok_or(Error::NoFrame)?;
        fresh()
    }
    /// Only a currently live native-floor jclass can name an admitted member.
    pub fn current_native_class_name(&self, t: ThreadKey, e: Env, r: Ref) -> Result<&str, Error> {
        self.ready(t, e)?;
        let state = self.state(t, e)?;
        let floor = state.native_floor.ok_or(Error::NoFrame)?;
        let entry = self.resolve(t, r)?.ok_or(Error::InvalidRef)?;
        if entry.owner != Some(t) || entry.depth < floor || entry.depth >= state.frames.len() {
            return Err(Error::WrongKind);
        }
        match entry.value.as_ref() {
            Object::Class(name) => Ok(name),
            _ => Err(Error::WrongKind),
        }
    }
    pub fn current_native_identity_matches(
        &self,
        t: ThreadKey,
        e: Env,
        reference: Ref,
        identity: &OwnedInstanceIdentity,
        owner: &str,
    ) -> Result<bool, Error> {
        self.ready(t, e)?;
        let state = self.state(t, e)?;
        let floor = state.native_floor.ok_or(Error::NoFrame)?;
        if identity.env != e {
            return Err(Error::WrongEnvironment);
        }
        if !matches!(identity.object.as_ref(), Object::OwnedInstance(n) if n == owner)
            || !self.classes.contains_key(owner)
        {
            return Err(Error::InvalidClass);
        }
        if reference == Ref::NULL {
            return Ok(false);
        }
        let entry = self.resolve(t, reference)?.ok_or(Error::InvalidRef)?;
        if entry.owner != Some(t) || entry.depth < floor || entry.depth >= state.frames.len() {
            return Err(Error::WrongKind);
        }
        Ok(Arc::ptr_eq(&entry.value, &identity.object))
    }
    pub fn object_type(&self, t: ThreadKey, e: Env, r: Ref) -> Result<&str, Error> {
        self.ready(t, e)?;
        Ok(self
            .resolve(t, r)?
            .ok_or(Error::InvalidRef)?
            .value
            .java_type())
    }
    /// Exact type, universal Object and the explicitly modeled exception
    /// superclass chain. No arbitrary application class loader/hierarchy.
    pub fn assignable(
        &self,
        t: ThreadKey,
        e: Env,
        r: Ref,
        descriptor: &str,
    ) -> Result<bool, Error> {
        self.ready(t, e)?;
        if crate::abi::field_kind(descriptor) != Ok(crate::abi::Kind::Object) {
            return Err(Error::WrongKind);
        }
        if r == Ref::NULL {
            return Ok(true);
        }
        let actual = self.object_type(t, e, r)?;
        let want = descriptor
            .strip_prefix('L')
            .and_then(|x| x.strip_suffix(';'))
            .unwrap_or(descriptor);
        Ok(modeled_assignable(actual, want))
    }
    pub fn new_string(&mut self, t: ThreadKey, e: Env, value: JavaString) -> Result<Ref, Error> {
        self.ready(t, e)?;
        let text = match RetainedText::new(value, self.text_bytes.clone()) {
            Ok(v) => v,
            Err(Error::Capacity) => {
                self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
                return Ok(Ref::NULL);
            }
            Err(err) => return Err(err),
        };
        match self.local(t, e, Arc::new(Object::Text(text))) {
            Err(Error::Capacity) => {
                self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
                Ok(Ref::NULL)
            }
            out => out,
        }
    }
    pub fn string(&self, t: ThreadKey, e: Env, r: Ref) -> Result<&JavaString, Error> {
        self.ready(t, e)?;
        match self.resolve(t, r)?.ok_or(Error::InvalidRef)?.value.as_ref() {
            Object::Text(v) => Ok(&v.value),
            _ => Err(Error::WrongKind),
        }
    }
    pub(crate) fn string_identity(&self, t: ThreadKey, e: Env, r: Ref) -> Result<Identity, Error> {
        self.state(t, e)?;
        let object = self.object(t, r)?;
        if !matches!(&*object, Object::Text(_)) {
            return Err(Error::WrongKind);
        }
        Ok(Identity(object))
    }
    /// Begin a host-to-guest native method/callback; the implicitly owned local
    /// frame cannot be popped by PopLocalFrame. Reentrant host entry is not admitted.
    pub fn begin_native(&mut self, t: ThreadKey, e: Env) -> Result<(), Error> {
        self.ready(t, e)?;
        if self.state(t, e)?.native_floor.is_some() {
            return Err(Error::NoFrame);
        }
        self.push_frame(t, e, 16)?;
        let state = self.threads.get_mut(&t).ok_or(Error::Detached)?;
        state.native_floor = Some(state.frames.len() - 1);
        Ok(())
    }
    /// Discard both implicit and explicit nested frames on native return,
    /// keeping global references and the pending exception alive for the caller.
    pub fn end_native(&mut self, t: ThreadKey, e: Env) -> Result<(), Error> {
        let floor = self.state(t, e)?.native_floor.ok_or(Error::NoFrame)?;
        let s = self.threads.get_mut(&t).ok_or(Error::Detached)?;
        if floor == 0 || floor >= s.frames.len() {
            return Err(Error::NoFrame);
        }
        self.reserved -= s.frames[floor..].iter().map(Frame::reserved).sum::<usize>();
        s.frames.truncate(floor);
        s.native_floor = None;
        self.refs
            .retain(|_, r| r.owner != Some(t) || r.depth < floor);
        Ok(())
    }
    pub fn push_frame(&mut self, t: ThreadKey, e: Env, capacity: i32) -> Result<(), Error> {
        let s = self.state(t, e)?;
        let cap = usize::try_from(capacity).map_err(|_| Error::Capacity)?;
        if s.frames.len() >= MAX_FRAMES || cap > self.available() {
            return Err(Error::Capacity);
        }
        self.threads
            .get_mut(&t)
            .expect("checked")
            .frames
            .push(Frame {
                guarantee: cap,
                live: 0,
            });
        self.reserved += cap;
        Ok(())
    }
    pub fn pop_frame(&mut self, t: ThreadKey, e: Env, keep: Ref) -> Result<Ref, Error> {
        let frames = &self.state(t, e)?.frames;
        let depth = frames.len() - 1;
        if depth == 0 || self.state(t, e)?.native_floor == Some(depth) {
            return Err(Error::NoFrame);
        }
        let frame = &frames[depth];
        let releasing = frame.reserved();
        let object = self.resolve(t, keep)?.map(|entry| entry.value.clone());
        if object
            .as_deref()
            .is_some_and(|v| matches!(v, Object::OwnedInstance(_) | Object::OwnedArray(_)))
            && self
                .state(t, e)?
                .native_floor
                .is_none_or(|floor| depth - 1 < floor)
        {
            return Err(Error::UnsupportedReferenceGraph);
        }
        let survivor = if object.is_some() {
            if self.available() + frame.live + releasing + frames[depth - 1].reserved() == 0 {
                return Err(Error::Capacity);
            }
            Ref(fresh()?)
        } else {
            Ref::NULL
        };
        self.refs
            .retain(|_, r| !(r.owner == Some(t) && r.depth == depth));
        self.reserved -= releasing;
        self.threads.get_mut(&t).expect("checked").frames.pop();
        if let Some(value) = object {
            self.insert_ref(survivor, value, Some(t), depth - 1);
        }
        Ok(survivor)
    }
    pub fn throw_new(&mut self, t: ThreadKey, e: Env, class_name: &str) -> Result<(), Error> {
        self.ready(t, e)?;
        if class_name.is_empty() || class_name.len() > 1024 {
            return Err(Error::InvalidClass);
        }
        self.threads.get_mut(&t).expect("checked").pending = Some(Arc::new(Object::Throwable {
            class: class_name.into(),
            message: None,
        }));
        Ok(())
    }
    pub fn instance_of(&self, t: ThreadKey, e: Env, obj: Ref, class: Ref) -> Result<bool, Error> {
        let want = self.class_name(t, e, class)?;
        if obj == Ref::NULL {
            return Ok(true);
        }
        Ok(modeled_assignable(self.object_type(t, e, obj)?, want))
    }
    pub fn throw_class(
        &mut self,
        t: ThreadKey,
        e: Env,
        class: Ref,
        message: Option<JavaString>,
    ) -> Result<(), Error> {
        let name = self.class_name(t, e, class)?;
        if !THROWABLE_CLASSES.contains(&name) {
            return Err(Error::WrongKind);
        }
        let name = name.to_owned();
        let message = match message
            .map(|v| RetainedText::new(v, self.text_bytes.clone()))
            .transpose()
        {
            Ok(v) => v,
            Err(Error::Capacity) => {
                self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
                return Err(Error::Capacity);
            }
            Err(err) => return Err(err),
        };
        let value = Arc::new(Object::Throwable {
            class: name,
            message,
        });
        self.threads.get_mut(&t).ok_or(Error::Detached)?.pending = Some(value);
        Ok(())
    }
    pub fn throw_object(&mut self, t: ThreadKey, e: Env, r: Ref) -> Result<(), Error> {
        self.ready(t, e)?;
        let value = self.object(t, r)?;
        if !matches!(&*value, Object::Throwable { .. }) {
            return Err(Error::WrongKind);
        }
        self.threads.get_mut(&t).ok_or(Error::Detached)?.pending = Some(value);
        Ok(())
    }
    /// An owned-model observer, not a generic Java Throwable.getMessage bridge.
    pub fn throwable_message(
        &self,
        t: ThreadKey,
        e: Env,
        r: Ref,
    ) -> Result<Option<&JavaString>, Error> {
        self.ready(t, e)?;
        match self.resolve(t, r)?.ok_or(Error::InvalidRef)?.value.as_ref() {
            Object::Throwable { message, .. } => Ok(message.as_ref().map(|v| &v.value)),
            _ => Err(Error::WrongKind),
        }
    }
    pub fn exception(&self, t: ThreadKey, e: Env) -> Result<Option<&str>, Error> {
        Ok(self.state(t, e)?.pending.as_deref().and_then(|v| match v {
            Object::Throwable { class, .. } => Some(class.as_str()),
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
    pub fn new_array(
        &mut self,
        t: ThreadKey,
        e: Env,
        element: Element,
        length: i32,
    ) -> Result<Ref, Error> {
        self.ready(t, e)?;
        let frame = self.threads[&t].frames.last().expect("root frame exists");
        if frame.reserved() == 0 && self.available() == 0 {
            return Err(Error::Capacity);
        }
        let array = Array::new(element, length, self.array_bytes.clone())?;
        self.local(t, e, Arc::new(Object::Array(array)))
    }
    pub(crate) fn array(&self, t: ThreadKey, e: Env, r: Ref) -> Result<&Array, Error> {
        self.ready(t, e)?;
        match self.resolve(t, r)?.ok_or(Error::InvalidRef)?.value.as_ref() {
            Object::Array(a) => Ok(a),
            _ => Err(Error::WrongKind),
        }
    }
    /// Borrow a copy of a supported primitive array, retaining the exact Java
    /// object, not a local-reference integer. Check the byte budget before
    /// allocating the snapshot. The embedding owns the writable guest buffer.
    pub fn array_copy(
        &self,
        t: ThreadKey,
        e: Env,
        r: Ref,
        kind: Element,
        max_bytes: usize,
    ) -> Result<(ArrayLease, Vec<u8>), Error> {
        let a = self.array(t, e, r)?;
        let n = i32::try_from(a.len()).map_err(|_| Error::Capacity)?;
        if a.bytes_in(kind, 0, n)? > max_bytes {
            return Err(Error::Capacity);
        }
        let bytes = a.read(kind, 0, n)?;
        Ok((
            ArrayLease {
                identity: Identity(self.object(t, r)?),
                kind,
                count: n,
            },
            bytes,
        ))
    }
    pub fn live_array_bytes(&self) -> usize {
        self.array_bytes.load(Ordering::Relaxed)
    }
    pub fn retained_text_bytes(&self) -> usize {
        self.text_bytes.load(Ordering::Relaxed)
    }
    pub fn reference_count(&self) -> usize {
        self.refs.len()
    }
}

/// Logical owner of an array elements copy. A valid alias may release it
/// while a Java exception is pending; stale/different objects may not.
#[derive(Debug)]
pub struct ArrayLease {
    identity: Identity,
    kind: Element,
    count: i32,
}
impl ArrayLease {
    pub fn validate(
        &self,
        vm: &Vm,
        t: ThreadKey,
        e: Env,
        r: Ref,
        kind: Element,
    ) -> Result<(), Error> {
        vm.state(t, e)?;
        if kind != self.kind || !self.identity.same(&Identity(vm.object(t, r)?)) {
            return Err(Error::WrongKind);
        }
        Ok(())
    }
    pub fn copy_back(
        &self,
        vm: &Vm,
        caller: (ThreadKey, Env),
        r: Ref,
        kind: Element,
        bytes: &[u8],
    ) -> Result<(), Error> {
        self.validate(vm, caller.0, caller.1, r, kind)?;
        match self.identity.0.as_ref() {
            Object::Array(a) => a.set(kind, 0, self.count, bytes),
            _ => Err(Error::WrongKind),
        }
    }
}

#[cfg(test)]
mod owned_instance_identity_tests {
    use super::*;
    #[test]
    fn field_member_tokens_and_classes_are_current_native_only() {
        let mut vm = Vm::new();
        let t = ThreadKey(1);
        let e = vm.attach(t).unwrap();
        vm.register_class("test/Field").unwrap();
        let outer = vm.find_class(t, e, "test/Field").unwrap();
        assert_eq!(vm.current_native_member_token(t, e), Err(Error::NoFrame));
        vm.begin_native(t, e).unwrap();
        assert_eq!(
            vm.current_native_class_name(t, e, outer),
            Err(Error::WrongKind)
        );
        let cls = vm.find_class(t, e, "test/Field").unwrap();
        assert_eq!(vm.current_native_class_name(t, e, cls), Ok("test/Field"));
        let id = vm.current_native_member_token(t, e).unwrap();
        let id2 = vm.current_native_member_token(t, e).unwrap();
        assert_ne!(id, id2);
        assert_ne!(id, cls.raw());
        let alias = vm.new_local(t, e, cls).unwrap();
        assert_ne!(id, alias.raw());
        assert_ne!(id2, alias.raw());
        let global = vm.new_global(t, e, cls).unwrap();
        assert_eq!(
            vm.current_native_class_name(t, e, global),
            Err(Error::WrongKind)
        );
        assert_eq!(
            vm.current_native_class_name(t, e, Ref::from_raw(id)),
            Err(Error::InvalidRef)
        );
        vm.end_native(t, e).unwrap();
        vm.begin_native(t, e).unwrap();
        assert_eq!(
            vm.current_native_class_name(t, e, cls),
            Err(Error::InvalidRef)
        );
        assert_ne!(vm.current_native_member_token(t, e).unwrap(), id);
        vm.end_native(t, e).unwrap();
    }
    #[test]
    fn owned_array_pin_is_exact_current_local_without_vm_array_storage() {
        let mut vm = Vm::new();
        let t = ThreadKey(1);
        let e = vm.attach(t).unwrap();
        for name in [
            "test/Node",
            "test/Token",
            "[Ltest/Node;",
            "[Ltest/Token;",
            "java/lang/Object",
        ] {
            vm.register_class(name).unwrap();
        }
        assert!(matches!(
            vm.owned_array_identity(t, e, "test/Node"),
            Err(Error::NoFrame)
        ));
        vm.begin_native(t, e).unwrap();
        let a = vm.owned_array_identity(t, e, "test/Node").unwrap();
        let b = vm.owned_array_identity(t, e, "test/Node").unwrap();
        assert!(matches!(
            vm.owned_array_identity(t, e, "[Ltest/Node;"),
            Err(Error::InvalidClass)
        ));
        assert_eq!(
            vm.localize_owned_array(t, e, &a, "test/Token"),
            Err(Error::InvalidClass)
        );
        let ar = vm.localize_owned_array(t, e, &a, "test/Node").unwrap();
        let br = vm.localize_owned_array(t, e, &b, "test/Node").unwrap();
        let alias = vm.new_local(t, e, ar).unwrap();
        assert!(vm.same(t, e, ar, alias).unwrap());
        assert!(!vm.same(t, e, ar, br).unwrap());
        assert_eq!(vm.object_type(t, e, ar), Ok("[Ltest/Node;"));
        assert!(vm
            .current_native_array_matches(t, e, alias, &a, "test/Node")
            .unwrap());
        assert!(!vm
            .current_native_array_matches(t, e, br, &a, "test/Node")
            .unwrap());
        assert_eq!(vm.array_length(t, e, ar), Err(Error::WrongKind));
        assert_eq!(vm.get_object_element(t, e, ar, 0), Err(Error::WrongKind));
        assert_eq!(
            vm.new_global(t, e, ar),
            Err(Error::UnsupportedReferenceGraph)
        );
        let cls = vm.find_class(t, e, "java/lang/Object").unwrap();
        assert_eq!(
            vm.new_object_array(t, e, 1, cls, ar),
            Err(Error::UnsupportedReferenceGraph)
        );
        assert_eq!(vm.live_object_slots(), 0);
        vm.push_frame(t, e, 2).unwrap();
        let nested = vm.localize_owned_array(t, e, &a, "test/Node").unwrap();
        let survivor = vm.pop_frame(t, e, nested).unwrap();
        assert!(vm.same(t, e, ar, survivor).unwrap());
        assert_eq!(vm.pop_frame(t, e, survivor), Err(Error::NoFrame));
        vm.end_native(t, e).unwrap();
        vm.begin_native(t, e).unwrap();
        assert_eq!(
            vm.current_native_array_matches(t, e, ar, &a, "test/Node"),
            Err(Error::InvalidRef)
        );
        let next = vm.localize_owned_array(t, e, &a, "test/Node").unwrap();
        assert!(vm
            .current_native_array_matches(t, e, next, &a, "test/Node")
            .unwrap());
        vm.end_native(t, e).unwrap();
    }
    #[test]
    fn pins_localize_to_distinct_and_aliased_current_native_refs_only() {
        let mut vm = Vm::new();
        let t = ThreadKey(1);
        let e = vm.attach(t).unwrap();
        vm.register_class("test/Parcel").unwrap();
        vm.register_class("test/Other").unwrap();
        let a = vm.owned_instance_identity(t, e, "test/Parcel").unwrap();
        let b = vm.owned_instance_identity(t, e, "test/Parcel").unwrap();
        assert_eq!(vm.reference_count(), 0);
        assert_eq!(
            vm.localize_owned_instance(t, e, &a, "test/Parcel"),
            Err(Error::NoFrame)
        );
        let outer = vm.create_instance(t, e, "test/Parcel").unwrap();
        let global = vm.new_global(t, e, outer).unwrap();
        vm.begin_native(t, e).unwrap();
        assert_eq!(
            vm.localize_owned_instance(t, e, &a, "test/Other"),
            Err(Error::InvalidClass)
        );
        let ar = vm.localize_owned_instance(t, e, &a, "test/Parcel").unwrap();
        let br = vm.localize_owned_instance(t, e, &b, "test/Parcel").unwrap();
        assert_ne!(ar, br);
        assert!(!vm.same(t, e, ar, br).unwrap());
        let alias = vm.new_local(t, e, ar).unwrap();
        assert_ne!(ar, alias);
        assert!(vm.same(t, e, ar, alias).unwrap());
        assert_eq!(
            vm.new_global(t, e, alias),
            Err(Error::UnsupportedReferenceGraph)
        );
        let cls = vm.find_class(t, e, "test/Parcel").unwrap();
        assert_eq!(
            vm.new_object_array(t, e, 1, cls, alias),
            Err(Error::UnsupportedReferenceGraph)
        );
        let arr = vm.new_object_array(t, e, 1, cls, Ref::NULL).unwrap();
        assert_eq!(
            vm.set_object_element(t, e, arr, 0, alias),
            Err(Error::UnsupportedReferenceGraph)
        );
        assert_eq!(vm.get_object_element(t, e, arr, 0).unwrap(), Ref::NULL);
        assert!(!vm
            .current_native_identity_matches(t, e, Ref::NULL, &a, "test/Parcel")
            .unwrap());
        assert_eq!(
            vm.current_native_identity_matches(t, e, alias, &a, "test/Other"),
            Err(Error::InvalidClass)
        );
        vm.delete(t, e, ar, RefKind::Local).unwrap();
        assert_eq!(
            vm.current_native_identity_matches(t, e, ar, &a, "test/Parcel"),
            Err(Error::InvalidRef)
        );
        assert!(vm
            .current_native_identity_matches(t, e, alias, &a, "test/Parcel")
            .unwrap());
        assert!(!vm
            .current_native_identity_matches(t, e, alias, &b, "test/Parcel")
            .unwrap());
        assert_eq!(
            vm.current_native_identity_matches(t, e, outer, &a, "test/Parcel"),
            Err(Error::WrongKind)
        );
        assert_eq!(
            vm.current_native_identity_matches(t, e, global, &a, "test/Parcel"),
            Err(Error::WrongKind)
        );
        assert_eq!(vm.pop_frame(t, e, alias), Err(Error::NoFrame));
        vm.push_frame(t, e, 4).unwrap();
        let nested = vm.new_local(t, e, alias).unwrap();
        let promoted = vm.pop_frame(t, e, nested).unwrap();
        assert_eq!(
            vm.current_native_identity_matches(t, e, nested, &a, "test/Parcel"),
            Err(Error::InvalidRef)
        );
        assert!(vm
            .current_native_identity_matches(t, e, promoted, &a, "test/Parcel")
            .unwrap());
        vm.end_native(t, e).unwrap();
        assert_eq!(vm.reference_count(), 2);
        vm.begin_native(t, e).unwrap();
        let fresh = vm.localize_owned_instance(t, e, &a, "test/Parcel").unwrap();
        assert_ne!(fresh, promoted);
        assert_eq!(
            vm.current_native_identity_matches(t, e, promoted, &a, "test/Parcel"),
            Err(Error::InvalidRef)
        );
        assert!(vm
            .current_native_identity_matches(t, e, fresh, &a, "test/Parcel")
            .unwrap());
        vm.end_native(t, e).unwrap();
        let mut other = Vm::new();
        let oe = other.attach(t).unwrap();
        other.register_class("test/Parcel").unwrap();
        other.begin_native(t, oe).unwrap();
        assert_eq!(
            other.localize_owned_instance(t, oe, &a, "test/Parcel"),
            Err(Error::WrongEnvironment)
        );
        other.end_native(t, oe).unwrap();
    }
}
