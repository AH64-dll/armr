//! Explicit dispatch table for implemented host methods only. Finding an
//! unknown guest method produces a pending Java error, not a synthetic success.
use crate::{
    abi::{
        field_kind, method_signature, read_jvalues, read_varargs, AbiError, Kind, RawArg, ReadGuest,
    },
    vm::{fresh, Env, Error, Ref, ThreadKey, Vm},
};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MethodError {
    InvalidMethod,
    Duplicate,
    UnknownId,
    Capacity,
    WrongCall,
    WrongReceiver,
    WrongArg,
    WrongResult,
    UnsupportedSlot(u16),
    Abi(AbiError),
    Vm(Error),
}
impl From<Error> for MethodError {
    fn from(v: Error) -> Self {
        Self::Vm(v)
    }
}
impl From<AbiError> for MethodError {
    fn from(v: AbiError) -> Self {
        Self::Abi(v)
    }
}
pub type Caller = (ThreadKey, Env);
pub type Handler = fn(&mut Vm, Caller, Ref, &[RawArg]) -> Result<RawArg, MethodError>;
type Key = (String, String, String, bool);
struct Entry {
    class: String,
    signature: String,
    is_static: bool,
    body: Handler,
}
#[derive(Default)]
pub struct Methods {
    ids: BTreeMap<Key, u64>,
    entries: BTreeMap<u64, Entry>,
}
#[derive(Clone, Copy, Debug)]
pub struct Call {
    pub receiver: Ref,
    pub method_id: u64,
    pub args_address: u64,
    pub slot: u16,
}
const MAX_METHODS: usize = 4096;
/// Shared nonreused ID allocator for host adapters. Authorization still
/// requires the actual registry, method signature and receiver.
pub fn new_host_method_id() -> Result<u64, MethodError> {
    fresh().map_err(Into::into)
}

impl Methods {
    /// Used only during trusted host registration. The method survives deletion
    /// of a local class reference. If a class is unloaded, replace its registry.
    pub fn define(
        &mut self,
        class: &str,
        name: &str,
        signature: &str,
        is_static: bool,
        body: Handler,
    ) -> Result<(), MethodError> {
        if class.is_empty()
            || class.len() > 1024
            || name.is_empty()
            || name.len() > 1024
            || name
                .bytes()
                .any(|b| matches!(b, 0 | b'.' | b'/' | b';' | b'[' | b'<' | b'>'))
        {
            return Err(MethodError::InvalidMethod);
        }
        method_signature(signature, is_static)?;
        let key = (class.into(), name.into(), signature.into(), is_static);
        if self.ids.contains_key(&key) {
            return Err(MethodError::Duplicate);
        }
        if self.ids.len() >= MAX_METHODS {
            return Err(MethodError::Capacity);
        }
        let id = new_host_method_id()?;
        self.ids.insert(key, id);
        self.entries.insert(
            id,
            Entry {
                class: class.to_owned(),
                signature: signature.into(),
                is_static,
                body,
            },
        );
        Ok(())
    }
    pub fn get_id(
        &self,
        vm: &mut Vm,
        caller: Caller,
        clazz: Ref,
        name: &str,
        signature: &str,
        is_static: bool,
    ) -> Result<u64, MethodError> {
        let class = vm.class_name(caller.0, caller.1, clazz)?;
        if name.is_empty() || name.len() > 1024 {
            return Err(MethodError::InvalidMethod);
        }
        method_signature(signature, is_static)?;
        if let Some(id) = self
            .ids
            .get(&(class.into(), name.into(), signature.into(), is_static))
        {
            return Ok(*id);
        }
        vm.throw_new(caller.0, caller.1, "java/lang/NoSuchMethodError")?;
        Ok(0)
    }

    /// A and V JNI call families only. Direct variadic register form, nonvirtual
    /// calls, constructors and a live desktop JVM remain explicitly unwired.
    pub fn call(
        &self,
        vm: &mut Vm,
        caller: Caller,
        call: Call,
        mem: &impl ReadGuest,
    ) -> Result<RawArg, MethodError> {
        let (idx, is_static) = match call.slot {
            34..=63 => (call.slot - 34, false),
            114..=143 => (call.slot - 114, true),
            n => return Err(MethodError::UnsupportedSlot(n)),
        };
        let varargs = match idx % 3 {
            1 => true,
            2 => false,
            _ => return Err(MethodError::UnsupportedSlot(call.slot)),
        };
        const KINDS: [Kind; 10] = [
            Kind::Object,
            Kind::Boolean,
            Kind::Byte,
            Kind::Char,
            Kind::Short,
            Kind::Int,
            Kind::Long,
            Kind::Float,
            Kind::Double,
            Kind::Void,
        ];
        let expected = KINDS[usize::from(idx / 3)];
        let item = self
            .entries
            .get(&call.method_id)
            .ok_or(MethodError::UnknownId)?;
        let sig = method_signature(&item.signature, is_static)?;
        let returns = if sig.returns == "V" {
            Kind::Void
        } else {
            field_kind(sig.returns)?
        };
        if returns != expected || is_static != item.is_static {
            return Err(MethodError::WrongCall);
        }
        let owner = if is_static {
            vm.class_name(caller.0, caller.1, call.receiver)?
        } else {
            vm.object_type(caller.0, caller.1, call.receiver)?
        };
        if owner != item.class && (is_static || item.class != "java/lang/Object") {
            return Err(MethodError::WrongReceiver);
        }
        let args = if varargs {
            read_varargs(mem, call.args_address, &sig)?
        } else {
            read_jvalues(mem, call.args_address, &sig)?
        };
        for (arg, desc) in args.iter().zip(&sig.parameters) {
            if arg.kind == Kind::Object
                && !vm.assignable(caller.0, caller.1, Ref::from_raw(arg.bits), desc)?
            {
                return Err(MethodError::WrongArg);
            }
        }
        let result = (item.body)(vm, caller, call.receiver, &args)?;
        // If the backend raised a real Java exception the JNI caller receives
        // a default result and inspects that pending exception separately.
        if vm.exception(caller.0, caller.1)?.is_some() {
            return Ok(RawArg {
                kind: returns,
                bits: 0,
            });
        }
        if result.kind != returns || (returns == Kind::Void && result.bits != 0) {
            return Err(MethodError::WrongResult);
        }
        if returns == Kind::Object
            && !vm.assignable(caller.0, caller.1, Ref::from_raw(result.bits), sig.returns)?
        {
            return Err(MethodError::WrongResult);
        }
        Ok(result)
    }
}
