//! Borrowed class and member names from the JNI host.
use super::*;
use crate::jni;
#[no_mangle]
extern "C" fn armr_jni_library_version_supported_v1(jint: u32) -> i32 {
    i32::from(armr_jni::vm::supported_library_version(jint))
}
#[repr(C)]
pub(super) struct Name {
    pub(super) data: *const c_char,
    pub(super) len: usize,
}
impl Name {
    pub(super) unsafe fn bytes(&self) -> Option<&[u8]> {
        if self.len == 0 {
            return Some(&[]);
        }
        if self.data.is_null() || self.len > isize::MAX as usize {
            return None;
        }
        // SAFETY: caller supplies a valid native byte view for the call.
        Some(unsafe { std::slice::from_raw_parts(self.data.cast(), self.len) })
    }
    pub(super) unsafe fn text(&self) -> Option<&str> {
        if self.data.is_null() || self.len == 0 || self.len > isize::MAX as usize {
            return None;
        }
        // SAFETY: the host holds the field under its lock for the call.
        std::str::from_utf8(unsafe { std::slice::from_raw_parts(self.data.cast(), self.len) }).ok()
    }
}
#[no_mangle]
unsafe extern "C" fn armr_jni_integer(class: Name, name: Name, out: &mut i32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: both views belong to the locked field.
        let Some(n) =
            (unsafe { class.text().zip(name.text()) }).and_then(|(c, k)| jni::integer(c, k))
        else {
            return 0;
        };
        *out = n;
        1
    }))
    .unwrap_or(0)
}
pub(super) type Receive = unsafe extern "C" fn(*mut c_void, *const c_char, usize) -> i32;
#[no_mangle]
unsafe extern "C" fn armr_jni_string(
    class: Name,
    name: Name,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: both views belong to the locked field.
        let Some(s) =
            (unsafe { class.text().zip(name.text()) }).and_then(|(c, k)| jni::string(c, k))
        else {
            return 0;
        };
        // SAFETY: the receiver copies the borrowed string synchronously.
        unsafe { receive(ctx, s.as_ptr().cast(), s.len()) }
    }))
    .unwrap_or(0)
}

use armr_jni::{
    abi::{field_kind, method_signature},
    text::{JavaString, MAX_UTF16_UNITS},
};
#[no_mangle]
unsafe extern "C" fn armr_jni_descriptor(input: Name, method: i32) -> i32 {
    catch_unwind(|| {
        // SAFETY: descriptor is borrowed for the duration of this check.
        let Some(s) = (unsafe { input.text() }) else {
            return 0;
        };
        match method {
            0 => field_kind(s).is_ok(),
            1 => method_signature(s, true).is_ok(),
            2 => method_signature(s, false).is_ok(),
            _ => false,
        }
        .into()
    })
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_jni_decode(input: Name, unit_count: *mut usize) -> i32 {
    catch_unwind(|| {
        if input.len > 3 * MAX_UTF16_UNITS {
            return 0;
        }
        // SAFETY: the host borrows the input and optional separate counter for this call.
        let Some(bytes) = (unsafe { input.bytes() }) else {
            return 0;
        };
        let Ok(value) = JavaString::from_storage(bytes) else {
            return 0;
        };
        // SAFETY: null or a live host size counter.
        if let Some(out) = unsafe { unit_count.as_mut() } {
            *out = value.units().len();
        }
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn armr_jni_scalar(
    class: Name,
    name: Name,
    signature: Name,
    out: &mut u32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the host holds all three views for the duration of this call.
        let Some(((c, n), s)) = (unsafe { class.text().zip(name.text()).zip(signature.text()) })
        else {
            return 0;
        };
        let Some(value) = jni::scalar(c, n, s) else {
            return 0;
        };
        *out = value;
        1
    }))
    .unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn armr_jni_lookup(
    class: Name,
    key: Name,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(|| {
        // SAFETY: names are borrowed for this call. The result is static.
        let Some((c, k)) = (unsafe { class.text().zip(key.text()) }) else {
            return 0;
        };
        let Some(s) = jni::lookup(c, k) else { return 0 };
        unsafe { receive(ctx, s.as_ptr().cast(), s.len()) }
    })
    .unwrap_or(0)
}

#[no_mangle]
unsafe extern "C" fn armr_jni_slot(
    vm: i32,
    index: usize,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    use jni::table::{slot, Slot};
    catch_unwind(|| {
        let Some(entry) = slot(vm != 0, index) else {
            return 0;
        };
        let kind = match entry {
            Slot::Reserved => return 1,
            Slot::Implemented(_) => 2,
            Slot::Unsupported(_) => 3,
        };
        let name = entry.name();
        // SAFETY: receiver copies the borrowed import name synchronously.
        if unsafe { receive(ctx, name.as_ptr().cast(), name.len()) } == 0 {
            0
        } else {
            kind
        }
    })
    .unwrap_or(0)
}

use crate::{heap::Heap, jni::reference};

#[no_mangle]
unsafe extern "C" fn armr_jni_allocate(heap: &Heap, kind: u32, ty: Name, input: Name) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: native strings remain borrowed during object allocation.
        let ty = if ty.len == 0 {
            ""
        } else if let Some(t) = unsafe { ty.text() } {
            t
        } else {
            return 0;
        };
        let bytes = if input.len == 0 {
            &[][..]
        } else {
            if input.data.is_null() || input.len > isize::MAX as usize {
                return 0;
            }
            // SAFETY: input is the caller's immutable payload.
            unsafe { std::slice::from_raw_parts(input.data.cast(), input.len) }
        };
        reference::allocate(heap, kind, ty, bytes).unwrap_or(0)
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_jni_recover(
    heap: &Heap,
    addr: u64,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(name) = reference::recover(heap, addr) else {
            return 0;
        };
        // SAFETY: the native receiver copies this string before returning.
        unsafe { receive(ctx, name.as_ptr().cast(), name.len()) }
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_jni_matches(source: Name, target: Name, assignable: i32) -> i32 {
    catch_unwind(|| {
        // SAFETY: the native caller holds both class names through the call.
        let Some((a, b)) = (unsafe { source.text().zip(target.text()) }) else {
            return 0;
        };
        if assignable != 0 {
            reference::assignable(a, b)
        } else {
            reference::matches(a, b)
        }
        .into()
    })
    .unwrap_or(0)
}

#[no_mangle]
extern "C" fn armr_jni_va_valid(list: &armr_jni::abi::VaList) -> i32 {
    catch_unwind(|| list.valid().into()).unwrap_or(0)
}
#[no_mangle]
extern "C" fn armr_jni_general(list: &armr_jni::abi::VaList, index: usize) -> u64 {
    catch_unwind(|| list.general(index).unwrap_or(0)).unwrap_or(0)
}

use crate::jni::policy::{Policy, Value};
#[no_mangle]
extern "C" fn armr_policy_create() -> *mut Policy {
    catch_unwind(|| Box::into_raw(Box::<Policy>::default())).unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
extern "C" fn armr_policy_create_offline() -> *mut Policy {
    catch_unwind(|| {
        Policy::for_offline_host()
            .ok()
            .map(Box::new)
            .map(Box::into_raw)
    })
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}
#[no_mangle]
unsafe extern "C" fn armr_policy_destroy(p: *mut Policy) {
    if !p.is_null() {
        // SAFETY: unique native owner, after the last dispatch.
        let _ = catch_unwind(|| unsafe { drop(Box::from_raw(p)) });
    }
}
#[no_mangle]
unsafe extern "C" fn armr_policy_load(
    p: &mut Policy,
    path: Name,
    err: *mut c_char,
    cap: usize,
) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: host path and error buffer live throughout startup.
        let result = unsafe { path.text() }
            .ok_or_else(|| String::from("invalid JNI policy path"))
            .and_then(|name| p.load(name));
        match result {
            Ok(n) => n,
            Err(e) => {
                // SAFETY: host supplied cap writable bytes.
                unsafe { write_message(err, cap, &e) };
                0
            }
        }
    }))
    .unwrap_or(0)
}
#[no_mangle]
unsafe extern "C" fn armr_policy_find(
    p: &Policy,
    kind: Name,
    class: Name,
    method: Name,
    sig: Name,
    bits: &mut u64,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the native caller owns all four names for this call.
        let Some(((k, c), (m, s))) = (unsafe {
            kind.text()
                .zip(class.text())
                .zip(method.text().zip(sig.text()))
        }) else {
            return 0;
        };
        let Some(v) = p.find(k, c, m, s) else {
            return 0;
        };
        let (code, text) = match v {
            Value::Bits(n) => {
                *bits = *n;
                return 1;
            }
            Value::Floating(n) => {
                *bits = *n;
                return 2;
            }
            Value::String(text) => (3, text),
            Value::Object(text) => (4, text),
            Value::Array(text) => (5, text),
        };
        // SAFETY: native receiver copies the result synchronously.
        if unsafe { receive(ctx, text.as_ptr().cast(), text.len()) } != 0 {
            code
        } else {
            -1
        }
    }))
    .unwrap_or(-1)
}
#[no_mangle]
unsafe extern "C" fn armr_jni_file_size(
    files: &crate::files::Files,
    name: Name,
    out: &mut u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: view is valid for the duration of this file lookup.
        let Some(size) = (unsafe { name.text() }).and_then(|s| files.mounted_size(s)) else {
            return 0;
        };
        *out = size;
        1
    }))
    .unwrap_or(0)
}

/// 1 parent delivered, 0 root/interface, -1 unknown (no class metadata).
#[no_mangle]
unsafe extern "C" fn armr_jni_parent(class: Name, ctx: *mut c_void, receive: Receive) -> i32 {
    catch_unwind(|| {
        // SAFETY: native layer provides a live span and synchronously copies output.
        match unsafe { class.text() }.and_then(crate::jni::hierarchy::parent) {
            Some(Some(name)) => {
                if unsafe { receive(ctx, name.as_ptr().cast(), name.len()) } != 0 {
                    1
                } else {
                    -1
                }
            }
            Some(None) => 0,
            None => -1,
        }
    })
    .unwrap_or(-1)
}
#[no_mangle]
unsafe extern "C" fn armr_jni_assignability(source: Name, target: Name) -> i32 {
    catch_unwind(|| {
        // SAFETY: native class metadata is held through dispatch.
        unsafe { source.text().zip(target.text()) }
            .and_then(|(a, b)| crate::jni::hierarchy::assignable(a, b))
            .map(i32::from)
            .unwrap_or(-1)
    })
    .unwrap_or(-1)
}

// Package-aware class token relations. The legacy framework-only ABI remains
// available; class declarations never issue a managed object or run methods.
#[no_mangle]
unsafe extern "C" fn armr_jni_package_parent(
    store: &crate::jni::payload::Store,
    files: *const crate::files::Files,
    class: Name,
    ctx: *mut c_void,
    receive: Receive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let parent = unsafe { class.text() }
            .and_then(|name| crate::jni::dex_types::parent(store, unsafe { files.as_ref() }, name));
        match parent {
            Some(Some(name)) => {
                if unsafe { receive(ctx, name.as_ptr().cast(), name.len()) } != 0 {
                    1
                } else {
                    -1
                }
            }
            Some(None) => 0,
            None => -1,
        }
    }))
    .unwrap_or(-1)
}
#[no_mangle]
unsafe extern "C" fn armr_jni_package_assignability(
    store: &crate::jni::payload::Store,
    files: *const crate::files::Files,
    source: Name,
    target: Name,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        unsafe { source.text().zip(target.text()) }
            .and_then(|(a, b)| {
                crate::jni::dex_types::assignability(store, unsafe { files.as_ref() }, a, b)
            })
            .map(i32::from)
            .unwrap_or(-1)
    }))
    .unwrap_or(-1)
}
