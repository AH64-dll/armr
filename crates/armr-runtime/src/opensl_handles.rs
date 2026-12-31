//! Authority for the supported OpenSL object identities, realized state,
//! interface types and engine/output-mix parentage. The native adapter owns
//! the real guest vtable allocations and native sink/worker lifetimes, and
//! serializes operations on this registry with its existing runtime mutex.
use std::{
    collections::{HashMap, HashSet},
    panic::{catch_unwind, AssertUnwindSafe},
};

const SUCCESS: u32 = 0;
const PRECONDITION: u32 = 1;
const INVALID: u32 = 2;
const MEMORY: u32 = 3;
const UNSUPPORTED: u32 = 12;
const INTERNAL: u32 = 13;
const MAX_OBJECTS: usize = 4096;
const ENGINE: u32 = 0;
const MIX: u32 = 1;
const PLAYER: u32 = 2;
const IF_ENGINE: u32 = 0;
const IF_PLAY: u32 = 1;
const IF_QUEUE: u32 = 2;
const IF_CONFIG: u32 = 3;
const IF_VOLUME: u32 = 4;
const IF_SEEK: u32 = 5;
const IF_COUNT: usize = 6;

#[repr(C)]
#[derive(Clone, Copy)]
struct Binding {
    handle: u64,
    kind: u32,
    reserved: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct View {
    handle: u64,
    engine: u64,
    mix: u64,
    kind: u32,
    realized: u32,
}

/// Compatibility-owned values; configuration records requested local
/// settings, never a claim the physical audio device honored a mode.
#[derive(Clone, Copy)]
struct Controls {
    level: i16,
    mute: bool,
    stereo: bool,
    position: i16,
    performance: u32,
    stream: u32,
}
impl Default for Controls {
    fn default() -> Self {
        Self {
            level: 0,
            mute: false,
            stereo: false,
            position: 0,
            performance: 1,
            stream: 3,
        }
    }
}
#[repr(C)]
#[derive(Default)]
struct ControlReply {
    value: u32,
    width: u32,
}
type Apply = extern "C" fn(*mut std::ffi::c_void, u32, i16, u32) -> i32;
#[repr(C)]
struct VolumeRequest {
    interface: u64,
    arg: u64,
    slot: u32,
    stereo: u32,
}
struct Endpoint {
    context: *mut std::ffi::c_void,
    apply: Apply,
}

struct Object {
    view: View,
    interfaces: [u64; IF_COUNT],
    children: usize,
    controls: Controls,
}
#[derive(Default)]
struct Registry {
    objects: HashMap<u64, Object>,
    interfaces: HashMap<u64, (u64, u32)>,
    // Published retired vtable addresses must not become live handles again.
    // The C++ bridge keeps the actual allocations pinned until shutdown.
    retired: HashSet<u64>,
    retired_objects: usize,
}
impl Registry {
    fn known(&self, handle: u64) -> bool {
        self.objects.contains_key(&handle)
            || self.interfaces.contains_key(&handle)
            || self.retired.contains(&handle)
    }
    fn parent(&self, engine: u64, mix: u64) -> u32 {
        match (self.objects.get(&engine), self.objects.get(&mix)) {
            (Some(e), Some(m))
                if e.view.kind == ENGINE
                    && e.view.realized == 1
                    && m.view.kind == MIX
                    && m.view.realized == 1
                    && m.view.engine == engine =>
            {
                SUCCESS
            }
            _ => PRECONDITION,
        }
    }
    fn add(&mut self, view: View, bindings: &[Binding]) -> u32 {
        if view.handle == 0
            || self.known(view.handle)
            || view.realized > 1
            || bindings.len() > IF_COUNT
        {
            return INVALID;
        }
        if self.objects.len() + self.retired_objects >= MAX_OBJECTS {
            return MEMORY;
        }
        match view.kind {
            ENGINE if view.engine == 0 && view.mix == 0 => (),
            MIX if view.mix == 0
                && self
                    .objects
                    .get(&view.engine)
                    .is_some_and(|e| e.view.kind == ENGINE && e.view.realized == 1) => {}
            PLAYER if self.parent(view.engine, view.mix) == SUCCESS => (),
            _ => return PRECONDITION,
        }
        let mut interfaces = [0; IF_COUNT];
        for binding in bindings {
            let k = binding.kind as usize;
            if !matches!(
                binding.kind,
                IF_ENGINE | IF_PLAY | IF_QUEUE | IF_CONFIG | IF_VOLUME | IF_SEEK
            ) || binding.reserved != 0
                || binding.handle == 0
                || binding.handle == view.handle
                || self.known(binding.handle)
                || interfaces[k] != 0
                || interfaces.contains(&binding.handle)
            {
                return INVALID;
            }
            interfaces[k] = binding.handle;
        }
        match view.kind {
            ENGINE if interfaces[IF_ENGINE as usize] != 0 && bindings.len() == 1 => (),
            MIX if bindings.is_empty() => (),
            PLAYER if interfaces[IF_ENGINE as usize] == 0 && interfaces[IF_PLAY as usize] != 0 => {}
            _ => return INVALID,
        }
        if self.objects.try_reserve(1).is_err()
            || self.interfaces.try_reserve(bindings.len()).is_err()
        {
            return MEMORY;
        }
        // Everything validated and reserved before any registry mutation.
        self.objects.insert(
            view.handle,
            Object {
                view,
                interfaces,
                children: 0,
                controls: Controls::default(),
            },
        );
        for binding in bindings {
            self.interfaces
                .insert(binding.handle, (view.handle, binding.kind));
        }
        if view.engine != 0 {
            self.objects.get_mut(&view.engine).unwrap().children += 1;
        }
        if view.mix != 0 {
            self.objects.get_mut(&view.mix).unwrap().children += 1;
        }
        SUCCESS
    }
    fn realize(&mut self, handle: u64) -> u32 {
        let Some(object) = self.objects.get_mut(&handle) else {
            return INVALID;
        };
        object.view.realized = 1;
        SUCCESS
    }
    fn get(&self, handle: u64, kind: u32, out: &mut u64) -> u32 {
        *out = 0;
        let Some(o) = self.objects.get(&handle) else {
            return INVALID;
        };
        // Preserve the supported compatibility subset's implicit pre-realize
        // interfaces; other requested player interfaces require Realize.
        let implicit = o.view.kind == PLAYER && matches!(kind, IF_PLAY | IF_QUEUE | IF_CONFIG);
        if o.view.realized == 0 && !implicit {
            return PRECONDITION;
        }
        let Some(&interface) = o.interfaces.get(kind as usize) else {
            return UNSUPPORTED;
        };
        if interface == 0 {
            return UNSUPPORTED;
        }
        *out = interface;
        SUCCESS
    }
    fn owner(&self, handle: u64, kind: u32, require: u32, out: &mut View) -> u32 {
        *out = View::default();
        let Some(&(owner, actual_kind)) = self.interfaces.get(&handle) else {
            return INVALID;
        };
        if kind != actual_kind || require > 1 {
            return INVALID;
        }
        let Some(o) = self.objects.get(&owner) else {
            return INTERNAL;
        };
        if require != 0 && o.view.realized == 0 {
            return PRECONDITION;
        }
        *out = o.view;
        SUCCESS
    }
    fn volume(
        &mut self,
        request: &VolumeRequest,
        endpoint: Endpoint,
        out: &mut ControlReply,
    ) -> u32 {
        *out = ControlReply::default();
        let VolumeRequest {
            interface,
            arg,
            slot,
            stereo,
        } = *request;
        if stereo > 1 {
            return INVALID;
        }
        let mut view = View::default();
        let result = self.owner(interface, IF_VOLUME, 1, &mut view);
        if result != SUCCESS {
            return result;
        }
        if slot >= 5 && stereo == 0 {
            return UNSUPPORTED;
        }
        let state = &mut self.objects.get_mut(&view.handle).unwrap().controls;
        let mut next = *state;
        match slot {
            0 => {
                next.level = arg as i16;
                if next.level > 0 {
                    return INVALID;
                }
            }
            3 => {
                let mute = arg as u32;
                if mute > 1 {
                    return INVALID;
                }
                next.mute = mute != 0;
            }
            5 => {
                let enabled = arg as u32;
                if enabled > 1 {
                    return INVALID;
                }
                next.stereo = enabled != 0;
            }
            7 => {
                next.position = arg as i16;
                if !(-1000..=1000).contains(&next.position) {
                    return INVALID;
                }
            }
            1 | 2 | 4 | 6 | 8 => {
                *out = match slot {
                    1 => ControlReply {
                        value: state.level as u16 as u32,
                        width: 2,
                    },
                    2 => ControlReply { value: 0, width: 2 },
                    4 => ControlReply {
                        value: state.mute.into(),
                        width: 4,
                    },
                    6 => ControlReply {
                        value: state.stereo.into(),
                        width: 4,
                    },
                    _ => ControlReply {
                        value: state.position as u16 as u32,
                        width: 2,
                    },
                };
                return SUCCESS;
            }
            _ => return UNSUPPORTED,
        }
        let (mode, value, flag) = if matches!(slot, 0 | 3) {
            (0, next.level, next.mute)
        } else {
            (1, next.position, next.stereo)
        };
        // The caller holds its native resource lock. Commit only after the
        // actual selected endpoint accepted the requested volume/pan change.
        if (endpoint.apply)(endpoint.context, mode, value, flag.into()) == 0 {
            return INTERNAL;
        }
        *state = next;
        SUCCESS
    }
    fn config(&mut self, interface: u64, key: &[u8], set: bool, value: &mut u32) -> u32 {
        let mut view = View::default();
        let result = self.owner(interface, IF_CONFIG, 0, &mut view);
        if result != SUCCESS {
            return result;
        }
        if set && view.realized != 0 {
            return PRECONDITION;
        }
        let state = &mut self.objects.get_mut(&view.handle).unwrap().controls;
        let (field, max) = match key {
            b"androidPerformanceMode" => (&mut state.performance, 3),
            b"androidPlaybackStreamType" => (&mut state.stream, 5),
            _ => return UNSUPPORTED,
        };
        if set {
            if *value > max {
                return INVALID;
            }
            *field = *value;
        } else {
            *value = *field;
        }
        SUCCESS
    }
    fn remove(&mut self, handle: u64, published: bool) -> u32 {
        let Some(o) = self.objects.get(&handle) else {
            return INVALID;
        };
        // An engine/output mix is not discarded while a dependent player or
        // mix is live. Normal destruction follows child-before-parent.
        if o.children != 0 {
            return PRECONDITION;
        }
        if published
            && self
                .retired
                .try_reserve(1 + o.interfaces.iter().filter(|&&v| v != 0).count())
                .is_err()
        {
            return MEMORY;
        }
        let o = self.objects.remove(&handle).unwrap();
        if o.view.engine != 0 {
            self.objects.get_mut(&o.view.engine).unwrap().children -= 1;
        }
        if o.view.mix != 0 {
            self.objects.get_mut(&o.view.mix).unwrap().children -= 1;
        }
        for interface in o.interfaces.into_iter().filter(|&v| v != 0) {
            self.interfaces.remove(&interface);
            if published {
                self.retired.insert(interface);
            }
        }
        if published {
            self.retired.insert(handle);
            self.retired_objects += 1;
        }
        SUCCESS
    }
}

#[no_mangle]
extern "C" fn armr_sl_handles_create_v1() -> *mut Registry {
    Box::into_raw(Box::new(Registry::default()))
}
#[no_mangle]
unsafe extern "C" fn armr_sl_handles_destroy_v1(p: *mut Registry) {
    if !p.is_null() {
        // SAFETY: native owner has shut down all callers and owns this box.
        unsafe { drop(Box::from_raw(p)) };
    }
}
#[no_mangle]
unsafe extern "C" fn armr_sl_handles_add_v1(
    r: &mut Registry,
    view: &View,
    bindings: *const Binding,
    count: usize,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if count > IF_COUNT || (count != 0 && bindings.is_null()) {
            return INVALID;
        }
        // SAFETY: caller supplies the bounded local native binding array.
        let bindings = if count == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(bindings, count) }
        };
        r.add(*view, bindings)
    }))
    .unwrap_or(INTERNAL)
}
#[no_mangle]
extern "C" fn armr_sl_handles_realize_v1(r: &mut Registry, handle: u64) -> u32 {
    catch_unwind(AssertUnwindSafe(|| r.realize(handle))).unwrap_or(INTERNAL)
}
/// Query the published object's realization; player playback is independent.
#[no_mangle]
extern "C" fn armr_sl_handles_state_v1(r: &Registry, handle: u64, out: &mut u32) -> u32 {
    match r.objects.get(&handle) {
        None => INVALID,
        Some(object) => {
            *out = if object.view.realized == 1 { 2 } else { 1 };
            SUCCESS
        }
    }
}
#[no_mangle]
extern "C" fn armr_sl_handles_get_v1(r: &Registry, handle: u64, kind: u32, out: &mut u64) -> u32 {
    catch_unwind(AssertUnwindSafe(|| r.get(handle, kind, out))).unwrap_or(INTERNAL)
}
#[no_mangle]
extern "C" fn armr_sl_handles_owner_v1(
    r: &Registry,
    handle: u64,
    kind: u32,
    require: u32,
    out: &mut View,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| r.owner(handle, kind, require, out))).unwrap_or(INTERNAL)
}
#[no_mangle]
extern "C" fn armr_sl_handles_parent_v1(r: &Registry, engine: u64, mix: u64) -> u32 {
    catch_unwind(AssertUnwindSafe(|| r.parent(engine, mix))).unwrap_or(INTERNAL)
}
#[no_mangle]
extern "C" fn armr_sl_handles_remove_v1(r: &mut Registry, handle: u64, published: u32) -> u32 {
    if published > 1 {
        return INVALID;
    }
    catch_unwind(AssertUnwindSafe(|| r.remove(handle, published != 0))).unwrap_or(INTERNAL)
}
#[no_mangle]
extern "C" fn armr_sl_handles_count_v1(r: &Registry) -> usize {
    r.objects.len()
}
#[no_mangle]
extern "C" fn armr_sl_handles_clear_v1(r: &mut Registry) {
    *r = Registry::default();
}

#[no_mangle]
extern "C" fn armr_sl_handles_volume_v1(
    r: &mut Registry,
    request: &VolumeRequest,
    context: *mut std::ffi::c_void,
    apply: Apply,
    out: &mut ControlReply,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        r.volume(request, Endpoint { context, apply }, out)
    }))
    .unwrap_or(INTERNAL)
}
#[no_mangle]
unsafe extern "C" fn armr_sl_handles_config_v1(
    r: &mut Registry,
    interface: u64,
    key: *const u8,
    len: usize,
    set: u32,
    value: &mut u32,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if key.is_null() || len > 64 || set > 1 {
            return INVALID;
        }
        // SAFETY: caller passes bounded native copy, never guest memory.
        let key = unsafe { std::slice::from_raw_parts(key, len) };
        r.config(interface, key, set != 0, value)
    }))
    .unwrap_or(INTERNAL)
}
