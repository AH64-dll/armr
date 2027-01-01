//! Flat reference arrays backed by real object identities. Reference-array
//! bodies are not admitted as elements: no untracked strong cycles. Primitive
//! array elements and nulls are supported. One slot budget per VM counts all
//! aliases, including bodies reachable only through pending guest references.
use super::{modeled_assignable, Env, Error, Object, Ref, ThreadKey, Vm};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
const MAX_ARRAY_SLOTS: usize = 65536;
const MAX_LIVE_SLOTS: usize = 262144;

pub(super) fn component_name(name: &str) -> Option<&str> {
    let rest = name.strip_prefix('[')?;
    if matches!(rest, "[B" | "[I" | "[J") {
        return Some(rest);
    }
    let component = rest.strip_prefix('L')?.strip_suffix(';')?;
    if component.is_empty()
        || component.len() > 1020
        || component
            .split('/')
            .any(|p| p.is_empty() || p.bytes().any(|b| matches!(b, b';' | b'.' | b'[' | 0)))
    {
        return None;
    }
    Some(component)
}

fn array_name(component: &str) -> Result<String, Error> {
    if matches!(component, "[B" | "[I" | "[J") {
        Ok(format!("[{component}"))
    } else if !component.starts_with('[') && component.len() <= 1020 {
        Ok(format!("[L{component};"))
    } else {
        Err(Error::UnsupportedReferenceGraph)
    }
}

#[derive(Debug)]
pub(super) struct ObjectArray {
    class: String,
    component: String,
    slots: Mutex<Vec<Option<Arc<Object>>>>,
    charge: usize,
    budget: Arc<AtomicUsize>,
}
impl Drop for ObjectArray {
    fn drop(&mut self) {
        self.budget.fetch_sub(self.charge, Ordering::Relaxed);
    }
}
impl ObjectArray {
    fn new(
        component: &str,
        count: usize,
        initial: Option<Arc<Object>>,
        budget: Arc<AtomicUsize>,
    ) -> Result<Self, Error> {
        if count > MAX_ARRAY_SLOTS {
            return Err(Error::Capacity);
        }
        let class = array_name(component)?;
        let mut slots = Vec::new();
        slots
            .try_reserve_exact(count)
            .map_err(|_| Error::Capacity)?;
        let charge = slots.capacity();
        budget
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(charge).filter(|x| *x <= MAX_LIVE_SLOTS)
            })
            .map_err(|_| Error::Capacity)?;
        slots.resize(count, initial);
        Ok(Self {
            class,
            component: component.into(),
            slots: Mutex::new(slots),
            charge,
            budget,
        })
    }
    pub(super) fn class(&self) -> &str {
        &self.class
    }
    fn allowed(&self, value: &Option<Arc<Object>>) -> Result<bool, Error> {
        check_value(&self.component, value)
    }
    fn len(&self) -> Result<usize, Error> {
        Ok(self.slots.lock().map_err(|_| Error::InvalidRange)?.len())
    }
}
fn check_value(want: &str, value: &Option<Arc<Object>>) -> Result<bool, Error> {
    let Some(v) = value else { return Ok(true) };
    if matches!(
        &**v,
        Object::Objects(_) | Object::OwnedInstance(_) | Object::OwnedArray(_)
    ) {
        return Err(Error::UnsupportedReferenceGraph);
    }
    Ok(modeled_assignable(v.java_type(), want))
}
impl Vm {
    pub fn live_object_slots(&self) -> usize {
        self.object_slots.load(Ordering::Relaxed)
    }

    pub fn array_length(&self, t: ThreadKey, e: Env, r: Ref) -> Result<usize, Error> {
        self.ready(t, e)?;
        match &*self.object(t, r)? {
            Object::Array(v) => Ok(v.len()),
            Object::Objects(v) => v.len(),
            _ => Err(Error::WrongKind),
        }
    }
    pub fn new_object_array(
        &mut self,
        t: ThreadKey,
        e: Env,
        length: i32,
        class: Ref,
        initial: Ref,
    ) -> Result<Ref, Error> {
        self.ready(t, e)?;
        if length < 0 {
            self.throw_new(t, e, "java/lang/NegativeArraySizeException")?;
            return Ok(Ref::NULL);
        }
        let component = self.class_name(t, e, class)?.to_owned();
        let own_class = array_name(&component)?;
        let val = self.resolve(t, initial)?.map(|r| r.value.clone());
        if !check_value(&component, &val)? {
            self.throw_new(t, e, "java/lang/ArrayStoreException")?;
            return Ok(Ref::NULL);
        }
        let array =
            match ObjectArray::new(&component, length as usize, val, self.object_slots.clone()) {
                Ok(v) => v,
                Err(Error::Capacity) => {
                    self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
                    return Ok(Ref::NULL);
                }
                Err(err) => return Err(err),
            };
        if let Err(err) = self.register_class(&own_class) {
            if err == Error::Capacity {
                self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
                return Ok(Ref::NULL);
            }
            return Err(err);
        }
        match self.local(t, e, Arc::new(Object::Objects(array))) {
            Err(Error::Capacity) => {
                self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
                Ok(Ref::NULL)
            }
            out => out,
        }
    }
    pub fn get_object_element(
        &mut self,
        t: ThreadKey,
        e: Env,
        r: Ref,
        index: i32,
    ) -> Result<Ref, Error> {
        self.ready(t, e)?;
        let obj = self.object(t, r)?;
        let Object::Objects(a) = &*obj else {
            return Err(Error::WrongKind);
        };
        let val = {
            let slots = a.slots.lock().map_err(|_| Error::InvalidRange)?;
            slots.get(index as usize).cloned()
        };
        match val {
            None => {
                self.throw_new(t, e, "java/lang/ArrayIndexOutOfBoundsException")?;
                Ok(Ref::NULL)
            }
            Some(None) => Ok(Ref::NULL),
            Some(Some(v)) => match self.local(t, e, v) {
                Err(Error::Capacity) => {
                    self.throw_new(t, e, "java/lang/OutOfMemoryError")?;
                    Ok(Ref::NULL)
                }
                out => out,
            },
        }
    }
    pub fn set_object_element(
        &mut self,
        t: ThreadKey,
        e: Env,
        r: Ref,
        index: i32,
        v: Ref,
    ) -> Result<(), Error> {
        self.ready(t, e)?;
        let obj = self.object(t, r)?;
        let Object::Objects(a) = &*obj else {
            return Err(Error::WrongKind);
        };
        let mut slots = a.slots.lock().map_err(|_| Error::InvalidRange)?;
        let Some(slot) = slots.get_mut(index as usize) else {
            self.throw_new(t, e, "java/lang/ArrayIndexOutOfBoundsException")?;
            return Ok(());
        };
        let val = self.resolve(t, v)?.map(|r| r.value.clone());
        if !a.allowed(&val)? {
            self.throw_new(t, e, "java/lang/ArrayStoreException")?;
        } else {
            *slot = val;
        }
        Ok(())
    }
}
