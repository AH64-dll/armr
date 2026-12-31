//! Live EGL request marshalling for the selected host config. The real driver
//! validates supported attributes and owns native objects; the guest gets a
//! bounded GLES-only virtual-window projection, not fabricated device support.
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    thread::ThreadId,
};
pub const SUCCESS: u32 = 0x3000;
const BAD_ATTRIBUTE: u32 = 0x3004;
const BAD_MATCH: u32 = 0x3009;
const BAD_PARAMETER: u32 = 0x300c;
const BAD_MEMORY: u32 = u32::MAX;
const NONE: i32 = 0x3038;
const DONT_CARE: i32 = -1;
const SURFACE_TYPE: i32 = 0x3033;
const RENDERABLE_TYPE: i32 = 0x3040;
const CONFORMANT: i32 = 0x3042;
const CONFIG_ID: i32 = 0x3028;
const WINDOW: i32 = 4;
const PBUFFER: i32 = 1;
const GLES: i32 = 4 | 0x40;
const WIDTH: i32 = 0x3057;
const HEIGHT: i32 = 0x3056;
const PBUFFER_KIND: u32 = 2;
const WINDOW_KIND: u32 = 3;

type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
type Match = unsafe extern "C" fn(*mut c_void, *const i32, usize, *mut i32) -> u32;

const DISPLAY: u32 = 1;
const CONFIG: u32 = 2;
const CONTEXT: u32 = 3;
const SURFACE: u32 = 4;
const SYNC: u32 = 5;
const ROOT: u32 = 1 << 31;
const MAX_BINDINGS: usize = 256;
const MAX_CONFIGS: usize = 256;
const MAX_OBJECTS: usize = 772 + MAX_CONFIGS - 1;
static NEXT_EGL: AtomicU64 = AtomicU64::new(0x4547_0000_0000_0001);
fn token() -> Option<u64> {
    NEXT_EGL
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < 0x4548_0000_0000_0000).then(|| n + 1)
        })
        .ok()
}
#[derive(Clone, Copy)]
struct Object {
    kind: u32,
    native: u64,
    flags: u32,
    retired: bool,
}
#[derive(Clone, Copy)]
struct Binding {
    context: u64,
    surface: u64,
}
#[derive(Default)]
struct State {
    errors: HashMap<ThreadId, u32>,
    terminated: bool,
    objects: HashMap<u64, Object>,
    native: HashMap<(u32, u64), u64>,
    bindings: HashMap<ThreadId, Binding>,
}
impl State {
    fn live(&self, kind: u32, handle: u64) -> Option<Object> {
        self.objects
            .get(&handle)
            .copied()
            .filter(|o| o.kind == kind && !o.retired)
    }
    fn bound(&self, handle: u64) -> bool {
        self.bindings
            .values()
            .any(|b| b.context == handle || b.surface == handle)
    }
    fn forget(&mut self, handle: u64) {
        if let Some(obj) = self.objects.remove(&handle) {
            self.native.remove(&(obj.kind, obj.native));
        }
    }
    fn reap(&mut self, handle: u64) {
        if self.objects.get(&handle).is_some_and(|o| o.retired) && !self.bound(handle) {
            self.forget(handle);
        }
    }
    fn release(&mut self, thread: ThreadId) {
        if let Some(old) = self.bindings.remove(&thread) {
            self.reap(old.context);
            self.reap(old.surface);
        }
    }
    fn bind(&mut self, thread: ThreadId, context: u64, surface: u64) {
        if context == 0 {
            self.release(thread);
            return;
        }
        let old = self.bindings.insert(thread, Binding { context, surface });
        if let Some(old) = old {
            self.reap(old.context);
            self.reap(old.surface);
        }
    }
}
#[derive(Default)]
pub struct ArmrEglState(Arc<Mutex<State>>);
impl ArmrEglState {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn register_thread(&self, thread: ThreadId) -> bool {
        EXIT.with(|cleanup| {
            let mut cleanup = cleanup.borrow_mut();
            cleanup.retain(|entry| entry.state.strong_count() != 0);
            let weak = Arc::downgrade(&self.0);
            if cleanup
                .iter()
                .any(|entry| Weak::ptr_eq(&entry.state, &weak))
            {
                return true;
            }
            if cleanup.len() >= 64 || cleanup.try_reserve(1).is_err() {
                return false;
            }
            cleanup.push(ThreadExit {
                state: weak,
                thread,
            });
            true
        })
    }
}
struct ThreadExit {
    state: Weak<Mutex<State>>,
    thread: ThreadId,
}
impl Drop for ThreadExit {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
            state.release(self.thread);
            state.errors.remove(&self.thread);
        }
    }
}
thread_local! {static EXIT:RefCell<Vec<ThreadExit>>=const{RefCell::new(Vec::new())};}

#[no_mangle]
pub extern "C" fn armr_egl_state_new_v1() -> *mut ArmrEglState {
    Box::into_raw(Box::new(ArmrEglState::default()))
}
/// # Safety
/// Sole native owner after all dispatches have ceased.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_state_drop_v1(state: *mut ArmrEglState) {
    if !state.is_null() {
        drop(unsafe { Box::from_raw(state) });
    }
}
/// # Safety
/// Live shared state, distinct actual calling thread.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_set_error_v1(state: *const ArmrEglState, error: u32) {
    if error == SUCCESS {
        return;
    }
    if let Some(state) = unsafe { state.as_ref() } {
        let thread = std::thread::current().id();
        if !state.register_thread(thread) {
            return;
        }
        let mut state = state.lock();
        if state.errors.contains_key(&thread) || state.errors.len() < MAX_BINDINGS {
            state.errors.insert(thread, error);
        }
    }
}
/// # Safety
/// Live shared state.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_take_error_v1(state: *const ArmrEglState) -> u32 {
    unsafe { state.as_ref() }
        .and_then(|s| s.lock().errors.remove(&std::thread::current().id()))
        .unwrap_or(SUCCESS)
}
/// # Safety
/// The native owner confirms allocation of a distinct driver object, or
/// installs one private host root. No native handle is published to guest.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_add_v2(
    state: *const ArmrEglState,
    kind: u32,
    native: u64,
    flags: u32,
) -> u64 {
    let Some(state) = (unsafe { state.as_ref() }) else {
        return 0;
    };
    if native == 0 || !matches!(kind, DISPLAY | CONFIG | CONTEXT | SURFACE | SYNC) {
        return 0;
    }
    let root = flags & ROOT != 0;
    if (matches!(kind, DISPLAY | CONFIG) && !root) || (kind == SYNC && root) {
        return 0;
    }
    if kind == SURFACE && !matches!(flags & !ROOT, PBUFFER_KIND | WINDOW_KIND) {
        return 0;
    }
    if kind != SURFACE && flags & !ROOT != 0 {
        return 0;
    }
    let mut state = state.lock();
    if let Some(&old) = state.native.get(&(kind, native)) {
        return if root && state.live(kind, old).is_some_and(|o| o.flags == flags) {
            old
        } else {
            0
        };
    }
    let count = state.objects.values().filter(|o| o.kind == kind).count();
    if state.objects.len() >= MAX_OBJECTS
        || count
            >= if kind == CONFIG {
                MAX_CONFIGS
            } else if kind == DISPLAY {
                1
            } else if kind == SYNC {
                256
            } else {
                257
            }
        || state.objects.try_reserve(1).is_err()
        || state.native.try_reserve(1).is_err()
    {
        return 0;
    }
    let Some(handle) = token() else {
        return 0;
    };
    state.objects.insert(
        handle,
        Object {
            kind,
            native,
            flags,
            retired: false,
        },
    );
    state.native.insert((kind, native), handle);
    handle
}
/// # Safety
/// Live state. An untrusted token can resolve only a currently live object
/// of precisely the requested kind; no numerical native-handle fallback.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_resolve_v2(
    state: *const ArmrEglState,
    kind: u32,
    handle: u64,
) -> u64 {
    unsafe { state.as_ref() }
        .and_then(|s| s.lock().live(kind, handle).map(|o| o.native))
        .unwrap_or(0)
}
/// # Safety
/// Native confirmed identity (e.g. an actual current driver object). Returns
/// a pending-destruction token until its final actual binding is released.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_current_v2(
    state: *const ArmrEglState,
    kind: u32,
    native: u64,
) -> u64 {
    unsafe { state.as_ref() }
        .and_then(|s| s.lock().native.get(&(kind, native)).copied())
        .unwrap_or(0)
}
/// # Safety
/// Live state, token lookup only.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_flags_v2(
    state: *const ArmrEglState,
    kind: u32,
    handle: u64,
) -> u32 {
    unsafe { state.as_ref() }
        .and_then(|s| s.lock().live(kind, handle).map(|o| o.flags))
        .unwrap_or(0)
}
/// # Safety
/// Native serializes actual EGL operations. Reserve binding bookkeeping
/// before calling the driver; a failed driver call does not alter binding.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_prepare_binding_v2(
    state: *const ArmrEglState,
    context: u64,
    surface: u64,
) -> i32 {
    let Some(state) = (unsafe { state.as_ref() }) else {
        return 0;
    };
    if context == 0 || surface == 0 {
        return i32::from(context == 0 && surface == 0);
    }
    let thread = std::thread::current().id();
    if !state.register_thread(thread) {
        return 0;
    }
    let mut s = state.lock();
    if s.live(CONTEXT, context).is_none() || s.live(SURFACE, surface).is_none() {
        return 0;
    }
    if !s.bindings.contains_key(&thread)
        && (s.bindings.len() >= MAX_BINDINGS || s.bindings.try_reserve(1).is_err())
    {
        return 0;
    }
    1
}
/// # Safety
/// After successful actual EGL bind/unbind and prior prepare under the same
/// native serialization boundary. Never call this for an unsuccessful driver call.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_bind_v2(state: *const ArmrEglState, context: u64, surface: u64) {
    if let Some(s) = unsafe { state.as_ref() } {
        s.lock().bind(std::thread::current().id(), context, surface);
    }
}
/// # Safety
/// Actual driver current context/surface passed by native, not supplied by guest.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_bound_v2(
    state: *const ArmrEglState,
    context: u64,
    surface: u64,
) -> i32 {
    let Some(s) = (unsafe { state.as_ref() }) else {
        return 0;
    };
    let s = s.lock();
    i32::from(
        s.bindings
            .get(&std::thread::current().id())
            .is_some_and(|b| {
                s.objects
                    .get(&b.context)
                    .is_some_and(|o| o.native == context)
                    && s.objects
                        .get(&b.surface)
                        .is_some_and(|o| o.native == surface)
            }),
    )
}
/// # Safety
/// Native confirms successful actual eglDestroy. Guest may no longer use
/// the token. Current reverse identity stays until the last binding ends.
/// Returns 2 for deferred retirement, 1 for immediate, 0 for invalid.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_retire_v2(
    state: *const ArmrEglState,
    kind: u32,
    handle: u64,
) -> u32 {
    let Some(s) = (unsafe { state.as_ref() }) else {
        return 0;
    };
    let mut s = s.lock();
    let Some(o) = s.live(kind, handle) else {
        return 0;
    };
    if o.flags & ROOT != 0 {
        return 0;
    }
    if s.bound(handle) {
        s.objects.get_mut(&handle).unwrap().retired = true;
        2
    } else {
        s.forget(handle);
        1
    }
}
/// # Safety
/// Live state, used exclusively by real host shutdown to enumerate every
/// remaining guest-created live object, not just thread-current ones.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_first_v2(state: *const ArmrEglState, kind: u32) -> u64 {
    unsafe { state.as_ref() }
        .and_then(|s| {
            s.lock().objects.iter().find_map(|(&id, o)| {
                (o.kind == kind && o.flags & ROOT == 0 && !o.retired).then_some(id)
            })
        })
        .unwrap_or(0)
}
/// # Safety
/// After actual native driver teardown, with no further active callbacks.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_reset_v2(state: *const ArmrEglState) {
    if let Some(s) = unsafe { state.as_ref() } {
        *s.lock() = State::default();
    }
}

/// # Safety
/// Live state. This is logical guest initialization, separate from the
/// actual privately retained host display.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_active_v3(state: *const ArmrEglState) -> i32 {
    unsafe { state.as_ref() }.map_or(0, |s| i32::from(!s.lock().terminated))
}
/// # Safety
/// Native owner has already retained the selected driver config for a
/// successful new guest initialize call.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_activate_v3(state: *const ArmrEglState) -> i32 {
    let Some(s) = (unsafe { state.as_ref() }) else {
        return 0;
    };
    let mut s = s.lock();
    if !s.objects.values().any(|o| o.kind == CONFIG && !o.retired) {
        return 0;
    }
    s.terminated = false;
    1
}
/// # Safety
/// Native serializes logical termination. A guest-created context or
/// surface (including deferred current ones), or sync must be retired first.
/// Only the guest config identity expires, never the private host display.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_deactivate_v3(state: *const ArmrEglState) -> i32 {
    let Some(s) = (unsafe { state.as_ref() }) else {
        return 0;
    };
    let mut s = s.lock();
    if s.objects.values().any(|o| o.flags & ROOT == 0) {
        return 0;
    }
    // All guest configuration tokens expire together. The private native
    // EGLDisplay/configs remain owned by the host and are enumerated anew.
    s.objects.retain(|_, o| o.kind != CONFIG);
    s.native.retain(|(kind, _), _| *kind != CONFIG);
    s.terminated = true;
    1
}

const EGL_SYNC_NAMES: [&[u8]; 5] = [
    b"eglCreateSyncKHR\0",
    b"eglDestroySyncKHR\0",
    b"eglClientWaitSyncKHR\0",
    b"eglGetSyncAttribKHR\0",
    b"eglWaitSyncKHR\0",
];
type SyncDriver =
    unsafe extern "C" fn(*mut c_void, u32, u64, u64, u32, u64, *mut u64, *mut i32) -> u32;

#[no_mangle]
pub extern "C" fn armr_egl_sync_name_v1(op: u32) -> *const std::ffi::c_char {
    EGL_SYNC_NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |name| name.as_ptr().cast())
}

/// Actual fence-only EGL_KHR_fence_sync and EGL_KHR_wait_sync boundary.
/// No Android native-fence FD or reusable sync object type.
/// # Safety
/// Live shared EGL state under native operation serialization, four
/// readable guest register words and writable result. Synchronous native
/// callbacks receive only validated private display/sync identities.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_sync_dispatch_v1(
    state: *const ArmrEglState,
    op: u32,
    regs: *const [u64; 4],
    result: *mut u64,
    ctx: *mut c_void,
    driver: SyncDriver,
    read: Read,
    write: Write,
) -> u32 {
    const BAD_DISPLAY: u32 = 0x3008;
    const NOT_INITIALIZED: u32 = 0x3001;
    const BAD_ALLOC: u32 = 0x3003;
    if state.is_null() || regs.is_null() || result.is_null() || ctx.is_null() {
        return BAD_MEMORY;
    }
    let r = unsafe { &*regs };
    unsafe {
        result.write(0);
    }
    let display = unsafe { armr_egl_resolve_v2(state, DISPLAY, r[0]) };
    if display == 0 {
        return BAD_DISPLAY;
    }
    if unsafe { armr_egl_active_v3(state) } == 0 {
        return NOT_INITIALIZED;
    }
    let memory = Memory { ctx, read, write };
    let mut raw = 0u64;
    let mut value = 0i32;
    if op == 0 {
        let kind = r[1] as u32;
        if kind != 0x30f9 {
            return BAD_PARAMETER;
        }
        if r[2] != 0 {
            match memory.int(r[2]) {
                Ok(NONE) => {}
                Ok(_) => return BAD_ATTRIBUTE,
                Err(e) => return e,
            }
        }
        let status = unsafe { driver(ctx, op, display, 0, kind, 0, &mut raw, &mut value) };
        if status != SUCCESS {
            return status;
        }
        if raw == 0 {
            return BAD_ALLOC;
        }
        // Unexpected duplicate native identity must never delete a
        // previously live fence during failed publication.
        if unsafe { armr_egl_current_v2(state, SYNC, raw) } != 0 {
            return BAD_ALLOC;
        }
        let token = unsafe { armr_egl_add_v2(state, SYNC, raw, 0) };
        if token == 0 {
            let mut ignored = 0;
            let _ = unsafe { driver(ctx, 1, display, raw, 0, 0, &mut ignored, &mut value) };
            return BAD_ALLOC;
        }
        unsafe {
            result.write(token);
        }
        return SUCCESS;
    }
    if op > 4 {
        return BAD_PARAMETER;
    }
    let sync = unsafe { armr_egl_resolve_v2(state, SYNC, r[1]) };
    if sync == 0 {
        return BAD_PARAMETER;
    }
    let arg = r[2] as u32;
    if op == 3 {
        // Fence type, status and condition are the only supported queries.
        if !matches!(arg, 0x30f1 | 0x30f7 | 0x30f8) {
            return BAD_ATTRIBUTE;
        }
        if let Err(e) = memory.write(r[3], &[0; 4], true) {
            return e;
        }
    }
    let timeout = if op == 2 { r[3] } else { 0 };
    let status = unsafe { driver(ctx, op, display, sync, arg, timeout, &mut raw, &mut value) };
    if status != SUCCESS {
        return status;
    }
    if op == 1 && unsafe { armr_egl_retire_v2(state, SYNC, r[1]) } != 1 {
        return BAD_PARAMETER;
    }
    if op == 3 {
        if let Err(e) = memory.write(r[3], &value.to_le_bytes(), false) {
            return e;
        }
    }
    unsafe {
        result.write(raw);
    }
    SUCCESS
}

struct Memory {
    ctx: *mut c_void,
    read: Read,
    write: Write,
}
impl Memory {
    fn int(&self, at: u64) -> Result<i32, u32> {
        let mut out = [0u8; 4];
        if at == 0
            || at.checked_add(3).is_none()
            || unsafe { (self.read)(self.ctx, at, out.as_mut_ptr().cast(), 4) } == 0
        {
            return Err(BAD_MEMORY);
        }
        Ok(i32::from_le_bytes(out))
    }
    fn write(&self, at: u64, bytes: &[u8], probe: bool) -> Result<(), u32> {
        if at == 0
            || at.checked_add(bytes.len() as u64 - 1).is_none()
            || unsafe {
                (self.write)(
                    self.ctx,
                    at,
                    if probe {
                        std::ptr::null()
                    } else {
                        bytes.as_ptr().cast()
                    },
                    bytes.len(),
                )
            } == 0
        {
            return Err(BAD_MEMORY);
        }
        Ok(())
    }
    fn parsed(&self, addr: u64) -> Result<Vec<(i32, i32)>, u32> {
        let mut out = Vec::new();
        if addr == 0 {
            return Ok(out);
        }
        for i in 0..32u64 {
            let at = addr.checked_add(i * 8).ok_or(BAD_MEMORY)?;
            let key = self.int(at)?;
            if key == NONE {
                return Ok(out);
            }
            let value = self.int(at.checked_add(4).ok_or(BAD_MEMORY)?)?;
            // EGL attribute lists use the last value for a repeated key.
            if let Some((_, old)) = out.iter_mut().find(|(k, _)| *k == key) {
                *old = value;
            } else {
                out.push((key, value));
            }
        }
        if self.int(addr.checked_add(32 * 8).ok_or(BAD_MEMORY)?)? == NONE {
            Ok(out)
        } else {
            Err(BAD_ATTRIBUTE)
        }
    }
}
#[repr(C)]
pub struct ArmrEglAttributes {
    words: [i32; 69],
    len: u32,
    no_match: u32,
}
impl ArmrEglAttributes {
    fn build(attrs: Vec<(i32, i32)>, no_match: bool) -> Result<Self, u32> {
        if attrs.len() > 34 {
            return Err(BAD_ATTRIBUTE);
        }
        let mut out = Self {
            words: [0; 69],
            len: 0,
            no_match: no_match.into(),
        };
        for (i, (k, v)) in attrs.into_iter().enumerate() {
            out.words[2 * i] = k;
            out.words[2 * i + 1] = v;
            out.len += 2;
        }
        out.words[out.len as usize] = NONE;
        out.len += 1;
        Ok(out)
    }
}
fn attrs(memory: &Memory, address: u64, kind: u32) -> Result<ArmrEglAttributes, u32> {
    let mut attrs = memory.parsed(address)?;
    let mut no_match = false;
    match kind {
        0 => {
            let config_id = attrs
                .iter()
                .any(|(k, v)| *k == CONFIG_ID && *v != DONT_CARE);
            if !attrs.iter().any(|(k, _)| *k == SURFACE_TYPE) {
                attrs.push((SURFACE_TYPE, WINDOW));
            }
            // The guest compatibility route is explicitly GLES2+, not ES1.
            if !attrs.iter().any(|(k, _)| *k == RENDERABLE_TYPE) {
                attrs.push((RENDERABLE_TYPE, 4));
            }
            for (key, value) in &mut attrs {
                if *value == DONT_CARE {
                    continue;
                }
                if *key == SURFACE_TYPE {
                    if *value >= 0 && *value & !(WINDOW | PBUFFER) != 0 {
                        no_match |= !config_id;
                    }
                    if *value & WINDOW != 0 {
                        *value = (*value & !WINDOW) | PBUFFER;
                    }
                }
                if matches!(*key, RENDERABLE_TYPE | CONFORMANT)
                    && *value >= 0
                    && *value & !GLES != 0
                {
                    no_match |= !config_id;
                }
            }
        }
        1 => {
            if let Some((_, v)) = attrs.iter().find(|(k, _)| *k == 0x3098) {
                if !matches!(*v, 2 | 3) {
                    return Err(BAD_MATCH);
                }
            } else {
                attrs.push((0x3098, 2));
            }
        }
        PBUFFER_KIND => {
            for (k, v) in &attrs {
                if matches!(*k, WIDTH | HEIGHT) && !(0..=4096).contains(v) {
                    return Err(BAD_PARAMETER);
                }
            }
        }
        WINDOW_KIND => {
            // Virtual window is backed by an actual fixed-size pbuffer.
            // Back buffer is inherent; unsupported requests are not ignored.
            if attrs.iter().any(|(k, v)| *k != 0x3086 || *v != 0x3084) {
                return Err(BAD_ATTRIBUTE);
            }
            attrs.clear();
        }
        _ => return Err(BAD_PARAMETER),
    }
    ArmrEglAttributes::build(attrs, no_match)
}
/// # Safety
/// Native owns the output structure and callback lifetime.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_attributes_v1(
    address: u64,
    kind: u32,
    context: *mut c_void,
    read: Read,
    write: Write,
    out: *mut ArmrEglAttributes,
) -> u32 {
    let Some(out) = (unsafe { out.as_mut() }) else {
        return BAD_MEMORY;
    };
    match attrs(
        &Memory {
            ctx: context,
            read,
            write,
        },
        address,
        kind,
    ) {
        Ok(a) => {
            *out = a;
            SUCCESS
        }
        Err(e) => e,
    }
}
/// # Safety
/// Native argument snapshot, driver/memory callbacks live for this call.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_choose_v1(
    choose: u32,
    args: *const u64,
    selected_config: u64,
    context: *mut c_void,
    read: Read,
    write: Write,
    driver: Match,
) -> u32 {
    let Some(args) = (unsafe { args.cast::<[u64; 5]>().as_ref() }) else {
        return BAD_MEMORY;
    };
    let m = Memory {
        ctx: context,
        read,
        write,
    };
    let result = (|| {
        let (address, output, cap, count) = if choose != 0 {
            (args[1], args[2], args[3] as i32, args[4])
        } else {
            (0, args[1], args[2] as i32, args[3])
        };
        if cap < 0 || count == 0 {
            return Err(BAD_PARAMETER);
        }
        let mut matches = 1;
        if choose != 0 {
            let attributes = attrs(&m, address, 0)?;
            let error = unsafe {
                driver(
                    context,
                    attributes.words.as_ptr(),
                    attributes.len as usize,
                    &mut matches,
                )
            };
            if error != SUCCESS {
                return Err(error);
            }
            if attributes.no_match != 0 {
                matches = 0;
            }
        }
        let n = if output == 0 {
            matches
        } else {
            matches.min(cap)
        };
        let bytes = n.to_le_bytes();
        m.write(count, &bytes, true)?;
        if n > 0 && output != 0 {
            if output.checked_add(8).is_none()
                || count.checked_add(4).is_none()
                || (output < count + 4 && count < output + 8)
            {
                return Err(BAD_PARAMETER);
            }
            m.write(output, &selected_config.to_le_bytes(), true)?;
            m.write(output, &selected_config.to_le_bytes(), false)?;
        }
        m.write(count, &bytes, false)
    })();
    result.err().unwrap_or(SUCCESS)
}
type Enumerate = unsafe extern "C" fn(*mut c_void, *const i32, *mut u64, usize, *mut usize) -> u32;
/// # Safety
/// Driver enumerates real compatible native configs into a bounded host buffer.
/// Rust exposes only opaque display-scoped tokens and preflights all guest output.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_choose_v2(
    state: *const ArmrEglState,
    choose: u32,
    args: *const u64,
    ctx: *mut c_void,
    read: Read,
    write: Write,
    enumerate: Enumerate,
) -> u32 {
    let Some(args) = (unsafe { args.cast::<[u64; 5]>().as_ref() }) else {
        return BAD_MEMORY;
    };
    let Some(_state) = (unsafe { state.as_ref() }) else {
        return BAD_PARAMETER;
    };
    let m = Memory { ctx, read, write };
    let result = (|| {
        let (address, output, cap, count) = if choose != 0 {
            (args[1], args[2], args[3] as i32, args[4])
        } else {
            (0, args[1], args[2] as i32, args[3])
        };
        if cap < 0 || count == 0 {
            return Err(BAD_PARAMETER);
        }
        let list = if choose != 0 {
            Some(attrs(&m, address, 0)?)
        } else {
            None
        };
        let mut native = [0u64; MAX_CONFIGS];
        let mut available = 0usize;
        let code = unsafe {
            enumerate(
                ctx,
                list.as_ref().map_or(std::ptr::null(), |a| a.words.as_ptr()),
                native.as_mut_ptr(),
                native.len(),
                &mut available,
            )
        };
        if code != SUCCESS {
            return Err(code);
        }
        if available > MAX_CONFIGS {
            return Err(0x3003);
        }
        if list.is_some_and(|a| a.no_match != 0) {
            available = 0;
        }
        let n = if output == 0 {
            available
        } else {
            available.min(cap as usize)
        };
        let bytes = (n as i32).to_le_bytes();
        m.write(count, &bytes, true)?;
        if output != 0 && n != 0 {
            let end = output.checked_add(8 * n as u64).ok_or(BAD_MEMORY)?;
            let count_end = count.checked_add(4).ok_or(BAD_MEMORY)?;
            if output < count_end && count < end {
                return Err(BAD_PARAMETER);
            }
            let mut out = [0u8; MAX_CONFIGS * 8];
            m.write(output, &out[..n * 8], true)?;
            for (i, &id) in native.iter().take(n).enumerate() {
                let token = unsafe { armr_egl_add_v2(state, CONFIG, id, ROOT) };
                if token == 0 {
                    return Err(0x3003);
                }
                out[8 * i..8 * i + 8].copy_from_slice(&token.to_le_bytes());
            }
            m.write(output, &out[..n * 8], false)?;
        }
        m.write(count, &bytes, false)
    })();
    result.err().unwrap_or(SUCCESS)
}
/// # Safety
/// Native callback lifetime. Writes only the checked exact integer outputs.
#[no_mangle]
pub unsafe extern "C" fn armr_egl_ints_v1(
    first: u64,
    a: i32,
    second: u64,
    b: i32,
    required: u32,
    context: *mut c_void,
    read: Read,
    write: Write,
) -> u32 {
    let m = Memory {
        ctx: context,
        read,
        write,
    };
    let result = (|| {
        if required != 0 && first == 0 {
            return Err(BAD_PARAMETER);
        }
        if first != 0
            && second != 0
            && (first.checked_add(4).is_none()
                || second.checked_add(4).is_none()
                || (first < second + 4 && second < first + 4))
        {
            return Err(BAD_PARAMETER);
        }
        for (ptr, value) in [(first, a), (second, b)] {
            if ptr != 0 {
                m.write(ptr, &value.to_le_bytes(), true)?;
            }
        }
        for (ptr, value) in [(first, a), (second, b)] {
            if ptr != 0 {
                m.write(ptr, &value.to_le_bytes(), false)?;
            }
        }
        Ok(())
    })();
    result.err().unwrap_or(SUCCESS)
}
#[no_mangle]
pub extern "C" fn armr_egl_config_value_v1(attribute: i32, value: i32) -> i32 {
    match attribute {
        SURFACE_TYPE => {
            if value & PBUFFER != 0 {
                PBUFFER | WINDOW
            } else {
                0
            }
        }
        RENDERABLE_TYPE | CONFORMANT => value & GLES,
        _ => value,
    }
}
