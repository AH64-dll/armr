//! Portable synthetic JNI table dispatcher. The caller owns checked guest
//! memory, and maps its *actual guest env pointer* to the current Env token.
//! Raw arguments below EXCLUDE the leading JNIEnv*. No PC/native code runs.
use crate::{
    abi::ReadGuest,
    array::Element,
    text::{JavaString, MAX_NEW_STRING_UTF_BYTES, MAX_UTF16_UNITS},
    vm::{Env, Error, Ref, RefKind, ThreadKey, Vm, JNI_VERSION},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DispatchError {
    BadAddress,
    InvalidName,
    InvalidLength,
    UnsupportedSlot(u16),
    Vm(Error),
}
impl From<Error> for DispatchError {
    fn from(e: Error) -> Self {
        Self::Vm(e)
    }
}

pub(crate) fn cstr(mem: &impl ReadGuest, base: u64, max: usize) -> Result<Vec<u8>, DispatchError> {
    if base == 0 {
        return Err(DispatchError::BadAddress);
    }
    let mut bytes = Vec::new();
    for i in 0..=max {
        let at = base
            .checked_add(i as u64)
            .ok_or(DispatchError::BadAddress)?;
        let mut b = [0];
        if !mem.read(at, &mut b) {
            return Err(DispatchError::BadAddress);
        }
        if b[0] == 0 {
            return Ok(bytes);
        }
        if i == max {
            return Err(DispatchError::InvalidLength);
        }
        bytes.push(b[0]);
    }
    unreachable!()
}

/// Read the bounded NewStringUTF input without assuming when the caller
/// wants to validate modified UTF-8.
pub fn read_utf_bytes(mem: &impl ReadGuest, address: u64) -> Result<Vec<u8>, DispatchError> {
    cstr(mem, address, MAX_NEW_STRING_UTF_BYTES)
}

/// Decode the little-endian jchar array supplied to NewString.
pub fn read_utf16(
    mem: &impl ReadGuest,
    address: u64,
    length: i32,
) -> Result<JavaString, DispatchError> {
    let count = usize::try_from(length).map_err(|_| DispatchError::InvalidLength)?;
    if count > MAX_UTF16_UNITS {
        return Err(DispatchError::InvalidLength);
    }
    let mut raw = vec![0; count * 2];
    if !raw.is_empty()
        && (address == 0
            || address.checked_add((raw.len() - 1) as u64).is_none()
            || !mem.read(address, &mut raw))
    {
        return Err(DispatchError::BadAddress);
    }
    let units: Vec<u16> = raw
        .chunks_exact(2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    Ok(JavaString::from_units(&units).map_err(Error::from)?)
}

/// Dispatch precisely the supported subset of JNI 1.6 slots. A missing
/// operation is distinct from a valid Java null, false, or void return.
pub fn call(
    vm: &mut Vm,
    thread: ThreadKey,
    env: Env,
    slot: u16,
    args: [u64; 3],
    mem: &impl ReadGuest,
) -> Result<u64, DispatchError> {
    if vm.get_env(thread, JNI_VERSION)? != env {
        return Err(Error::WrongEnvironment.into());
    }
    let r = Ref::from_raw(args[0]);
    Ok(match slot {
        4 => u64::from(JNI_VERSION),
        6 => {
            let name = cstr(mem, args[0], 1024)?;
            let s = std::str::from_utf8(&name).map_err(|_| DispatchError::InvalidName)?;
            if s.is_empty() {
                return Err(DispatchError::InvalidName);
            }
            vm.find_class(thread, env, s)?.raw()
        }
        13 => {
            vm.throw_object(thread, env, r)?;
            0
        }
        14 => {
            let msg = if args[1] == 0 {
                None
            } else {
                let b = cstr(mem, args[1], MAX_NEW_STRING_UTF_BYTES)?;
                Some(JavaString::from_modified_utf8(&b).map_err(Error::from)?)
            };
            match vm.throw_class(thread, env, r, msg) {
                Ok(()) => 0,
                Err(Error::Capacity)
                    if vm.exception(thread, env)? == Some("java/lang/OutOfMemoryError") =>
                {
                    u64::from(u32::MAX)
                }
                Err(e) => return Err(e.into()),
            }
        }
        32 => u64::from(vm.instance_of(thread, env, r, Ref::from_raw(args[1]))?),
        15 => vm.exception_occurred(thread, env)?.raw(),
        17 => {
            vm.exception_clear(thread, env)?;
            0
        }
        19 => {
            vm.push_frame(thread, env, args[0] as i32)?;
            0
        }
        20 => vm.pop_frame(thread, env, r)?.raw(),
        21 => vm.new_global(thread, env, r)?.raw(),
        22 => {
            vm.delete(thread, env, r, RefKind::Global)?;
            0
        }
        23 => {
            vm.delete(thread, env, r, RefKind::Local)?;
            0
        }
        24 => u64::from(vm.same(thread, env, r, Ref::from_raw(args[1]))?),
        25 => vm.new_local(thread, env, r)?.raw(),
        31 => {
            let name = vm.object_type(thread, env, r)?.to_owned();
            vm.find_class(thread, env, &name)?.raw()
        }
        163 => vm
            .new_string(thread, env, read_utf16(mem, args[0], args[1] as i32)?)?
            .raw(),
        164 => vm.string(thread, env, r)?.units().len() as u64,
        167 => {
            let raw = read_utf_bytes(mem, args[0])?;
            vm.new_string(
                thread,
                env,
                JavaString::from_modified_utf8(&raw).map_err(Error::from)?,
            )?
            .raw()
        }
        168 => vm.string(thread, env, r)?.modified_utf8_len() as u64,
        171 => vm.array_length(thread, env, r)? as u64,
        172 => vm
            .new_object_array(
                thread,
                env,
                args[0] as i32,
                Ref::from_raw(args[1]),
                Ref::from_raw(args[2]),
            )?
            .raw(),
        173 => vm.get_object_element(thread, env, r, args[1] as i32)?.raw(),
        174 => {
            vm.set_object_element(thread, env, r, args[1] as i32, Ref::from_raw(args[2]))?;
            0
        }
        176 | 179 | 180 => vm
            .new_array(
                thread,
                env,
                match slot {
                    176 => Element::Byte,
                    179 => Element::Int,
                    _ => Element::Long,
                },
                args[0] as i32,
            )?
            .raw(),
        228 => u64::from(vm.exception(thread, env)?.is_some()),
        n => return Err(DispatchError::UnsupportedSlot(n)),
    })
}

/// Destination writes must be all-or-nothing, to a checked writable guest mapping.
pub trait WriteGuest: ReadGuest {
    fn write(&mut self, address: u64, bytes: &[u8]) -> bool;
}
/// Register-shaped region operation: args = [jarray, start, element_count, guest_buffer].
pub fn array_region(
    vm: &Vm,
    t: ThreadKey,
    e: Env,
    slot: u16,
    args: [u64; 4],
    mem: &mut impl WriteGuest,
) -> Result<(), DispatchError> {
    let (kind, set) = match slot {
        200 => (Element::Byte, false),
        203 => (Element::Int, false),
        204 => (Element::Long, false),
        208 => (Element::Byte, true),
        211 => (Element::Int, true),
        212 => (Element::Long, true),
        n => return Err(DispatchError::UnsupportedSlot(n)),
    };
    let array = vm.array(t, e, Ref::from_raw(args[0]))?;
    let start = args[1] as i32;
    let count = args[2] as i32;
    let length = array.bytes_in(kind, start, count)?;
    if length == 0 {
        return Ok(());
    }
    let at = args[3];
    if at == 0 || at.checked_add((length - 1) as u64).is_none() {
        return Err(DispatchError::BadAddress);
    }
    if set {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| Error::Capacity)?;
        bytes.resize(length, 0);
        if !mem.read(at, &mut bytes) {
            return Err(DispatchError::BadAddress);
        }
        array.set(kind, start, count, &bytes)?;
    } else if !mem.write(at, &array.read(kind, start, count)?) {
        return Err(DispatchError::BadAddress);
    }
    Ok(())
}
