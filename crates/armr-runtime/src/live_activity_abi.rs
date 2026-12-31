//! Production native-only Activity lifecycle using the checked Rust NDK ABI.
//! The C++ adapter owns the actual CPU calls, window/events and JNI references.
//! No DEX is supplied. Native saved-instance bytes are transferred only for
//! an actual explicit Activity recreation, not a synthetic disk save. The
//! optional input queue is the bounded Rust-owned native event capability.
use super::{guarded, input_queue_abi};
use crate::{
    activity_control_abi,
    heap::{Heap, Kind},
    Runtime,
};
use armr_android::{
    native::{
        AbiError, Delivery, Fields, Host, Layout, NativeActivity, ACTIVITY_BYTES, CALLBACK_BYTES,
        MAX_SAVED_BYTES,
    },
    Event, Phase,
};
use std::{
    ffi::{c_char, c_int, c_void, CStr},
    ptr::NonNull,
    thread::{self, ThreadId},
};

#[repr(C)]
#[derive(Clone, Copy)]
struct Callbacks {
    context: *mut c_void,
    code: unsafe extern "C" fn(*mut c_void, u64) -> u64,
    invoke: unsafe extern "C" fn(*mut c_void, u64, *const u64, usize, *mut u64) -> c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    vm: u64,
    env: u64,
    clazz: u64,
    asset_manager: u64,
    entry: u64,
    window: u64,
    width: u32,
    height: u32,
}

// Pinned host-owned allocations cannot be freed/reused by guest malloc/free.
// The native host must drop its live activity before destroying the runtime.
struct Pinned {
    heap: NonNull<Heap>,
    address: u64,
}
impl Pinned {
    fn new(heap: NonNull<Heap>, bytes: usize) -> Result<Self, String> {
        let address = unsafe { heap.as_ref() }
            .write()
            .alloc(bytes as u64, 16, Kind::Pinned, 0);
        if address == 0 {
            return Err("native activity guest storage unavailable".into());
        }
        Ok(Self { heap, address })
    }
}
impl Drop for Pinned {
    fn drop(&mut self) {
        let _ = unsafe { self.heap.as_ref() }
            .write()
            .release(self.address, true);
    }
}

// Once an Activity entry can start guest pthreads, its ABI storage cannot
// be recycled merely because the owner callback failed. Failure terminates
// the isolated native game process; retain these few pinned allocations
// until process teardown. Normal close frees them only after real workers
// have stopped accessing them.
struct ActivityStorage {
    blocks: Vec<Pinned>,
    entered: bool,
    orderly: bool,
    quiesced: bool,
}
impl Drop for ActivityStorage {
    fn drop(&mut self) {
        // Quiescence was checked against actual worker state by the owner
        // after Destroy, before any subsequent Activity starts. That proof
        // stays valid even while the replacement's new worker is now alive.
        if self.entered && (!self.orderly || !self.quiesced) {
            for block in self.blocks.drain(..) {
                std::mem::forget(block);
            }
        }
    }
}

// The async finish capability is bound to this exact Activity allocation
// before the guest entry can execute. Unbind is exact and idempotent; a
// retired guest pointer can never signal a replacement Activity.
struct ActivityBinding {
    runtime: NonNull<Runtime>,
    address: u64,
    bound: bool,
}
impl ActivityBinding {
    fn new(runtime: NonNull<Runtime>, address: u64, input: Input) -> Result<Self, String> {
        activity_control_abi::bind_activity(
            unsafe { runtime.as_ref() },
            address,
            Some((input.asset_manager, input.width, input.height)),
        )?;
        Ok(Self {
            runtime,
            address,
            bound: true,
        })
    }
    fn requested(&self) -> Result<bool, String> {
        if !self.bound {
            return Ok(false);
        }
        activity_control_abi::finish_requested(unsafe { self.runtime.as_ref() }, self.address)
    }
    fn unbind(&mut self) {
        if self.bound {
            activity_control_abi::unbind_activity(unsafe { self.runtime.as_ref() }, self.address);
            self.bound = false;
        }
    }
}
impl Drop for ActivityBinding {
    fn drop(&mut self) {
        self.unbind();
    }
}

struct Bridge<'a> {
    runtime: &'a Runtime,
    callbacks: Callbacks,
    heap: NonNull<Heap>,
}
impl Host for Bridge<'_> {
    fn read(&self, at: u64, dst: &mut [u8]) -> bool {
        self.runtime.host.read(at, dst)
    }
    fn write(&mut self, at: u64, src: &[u8]) -> bool {
        self.runtime.host.write(at, src)
    }
    fn data_id(&self, at: u64, len: usize) -> Option<u64> {
        unsafe { self.heap.as_ref() }
            .read()
            .pinned_activity_id(at, len)
    }
    fn code_id(&self, pc: u64) -> Option<u64> {
        let id = unsafe { (self.callbacks.code)(self.callbacks.context, pc) };
        (id != 0).then_some(id)
    }
    fn call_guest(&mut self, pc: u64, args: &[u64]) -> Result<u64, AbiError> {
        let mut out = 0;
        match unsafe {
            (self.callbacks.invoke)(
                self.callbacks.context,
                pc,
                args.as_ptr(),
                args.len(),
                &mut out,
            )
        } {
            1 => Ok(out),
            -2 => Err(AbiError::GuestProcessExit),
            _ => Err(AbiError::GuestFault),
        }
    }
    fn call_content_rect(
        &mut self,
        pc: u64,
        activity: u64,
        rect: [i32; 4],
    ) -> Result<(), AbiError> {
        let area = Pinned::new(self.heap, 16).map_err(|_| AbiError::Memory)?;
        let mut bytes = [0; 16];
        for (out, n) in bytes.chunks_exact_mut(4).zip(rect) {
            out.copy_from_slice(&n.to_le_bytes());
        }
        if !self.write(area.address, &bytes) {
            return Err(AbiError::Memory);
        }
        let result = self.call_guest(pc, &[activity, area.address]).map(|_| ());
        if result.is_err() {
            // Callback failure is terminal; a guest worker must never see
            // recycled callback memory while cooperative cancellation runs.
            std::mem::forget(area);
        }
        result
    }
    fn take_saved(&mut self, address: u64, size: usize) -> Result<Vec<u8>, AbiError> {
        crate::saved_transfer::take_saved(self.runtime, address, size)
    }
}

struct Live {
    runtime: NonNull<Runtime>,
    callbacks: Callbacks,
    heap: NonNull<Heap>,
    owner: ThreadId,
    activity: NativeActivity,
    layout: Layout,
    storage: ActivityStorage,
    binding: ActivityBinding,
    window: u64,
    queue: Option<u64>,
    queue_callbacks: bool,
    // Logical startup is active; later focus and visibility are independent
    // actual owner-window observations. Minimize retains the EGL surface.
    host_focused: bool,
    minimized: bool,
}
fn check_callbacks(
    bridge: &Bridge<'_>,
    layout: Layout,
    require_draw: bool,
) -> Result<bool, String> {
    let mut table = [0; CALLBACK_BYTES];
    if !bridge.read(layout.callbacks, &mut table) {
        return Err("native activity callback table unreadable".into());
    }
    let at = |slot: usize| u64::from_le_bytes(table[slot * 8..(slot + 1) * 8].try_into().unwrap());
    // Official native_app_glue registers onSaveInstanceState even when a
    // process closes normally. A real save callback is delivered only on
    // an explicit recreation; ordinary close does not invent OS state.
    // The bounded queue requires both actual lifetime callbacks.
    let queue = at(11) != 0;
    if queue != (at(12) != 0) {
        return Err("native activity requires paired input queue lifetime callbacks".into());
    }
    if require_draw && at(9) == 0 {
        return Err("native activity requires a registered window-redraw callback".into());
    }
    Ok(queue)
}
impl Drop for Live {
    fn drop(&mut self) {
        if let Some(queue) = self.queue.take() {
            input_queue_abi::destroy_queue(unsafe { self.runtime.as_ref() }, queue);
        }
    }
}
impl Live {
    fn dispatch(&mut self, event: Event, require_draw: bool) -> Result<Delivery, String> {
        if self.owner != thread::current().id() {
            return Err("native activity belongs to its load thread".into());
        }
        let mut bridge = Bridge {
            runtime: unsafe { self.runtime.as_ref() },
            callbacks: self.callbacks,
            heap: self.heap,
        };
        if let Err(e) = self.validate_callbacks(&bridge, require_draw) {
            self.activity.cancel();
            return Err(e);
        }
        let result = self
            .activity
            .dispatch(&mut bridge, 1, event)
            .map_err(|e| format!("native activity {event:?}: {e:?}"))?;
        // onDestroy may clear all callback registrations. Other callbacks
        // must not newly request an unsupported queue/saved-instance service.
        if event != Event::Destroy {
            if let Err(e) = self.validate_callbacks(&bridge, false) {
                self.activity.cancel();
                return Err(e);
            }
        }
        Ok(result)
    }
    fn validate_callbacks(&self, bridge: &Bridge<'_>, require_draw: bool) -> Result<(), String> {
        if check_callbacks(bridge, self.layout, require_draw)? != self.queue_callbacks {
            return Err(
                "native activity changed input queue lifetime contract after onCreate".into(),
            );
        }
        Ok(())
    }
    fn check_owner(&self) -> Result<(), String> {
        if self.owner != thread::current().id() {
            return Err("native activity belongs to its load thread".into());
        }
        Ok(())
    }
    fn finish_requested(&self) -> Result<bool, String> {
        self.check_owner()?;
        self.binding.requested()
    }
    fn window_flags(&self) -> u32 {
        let (window, _, focused) = self.activity.resources();
        let visible =
            window.is_some() && !self.minimized && self.activity.phase() == Phase::Resumed;
        u32::from(visible) | (u32::from(visible && focused) << 1)
    }
    fn host_window_state(&mut self, action: u32) -> Result<u32, String> {
        self.check_owner()?;
        match action {
            0 => self.host_focused = false,
            1 => self.host_focused = true,
            2 => self.minimized = true,
            3 => self.minimized = false,
            _ => return Err("unknown native activity window state action".into()),
        }
        if self.finish_requested()? {
            return Ok(self.window_flags());
        }
        let (_, _, focused) = self.activity.resources();
        let target_focus = self.host_focused && !self.minimized;
        if focused && !target_focus {
            self.dispatch(Event::Focus(false), false)?;
            if self.finish_requested()? {
                return Ok(self.window_flags());
            }
        }
        if self.minimized && self.activity.phase() == Phase::Resumed {
            self.dispatch(Event::Pause, false)?;
        } else if !self.minimized && self.activity.phase() == Phase::Paused {
            self.dispatch(Event::Resume, false)?;
        }
        if self.finish_requested()? {
            return Ok(self.window_flags());
        }
        let (_, _, focused) = self.activity.resources();
        if target_focus && !focused && self.activity.phase() == Phase::Resumed {
            self.dispatch(Event::Focus(true), false)?;
        }
        Ok(self.window_flags())
    }
    fn input_queue(&self) -> Result<Option<u64>, String> {
        if self.owner != thread::current().id() {
            return Err("native activity input belongs to its load thread".into());
        }
        Ok(self.queue.filter(|_| self.activity.accepts_pointer_input()))
    }
}
fn path_block(bridge: &mut Bridge<'_>, path: &str) -> Result<Pinned, String> {
    let bytes = path.as_bytes();
    let p = Pinned::new(bridge.heap, bytes.len() + 1)?;
    let mut nul = bytes.to_vec();
    nul.push(0);
    if !bridge.write(p.address, &nul) {
        return Err("native activity path write failed".into());
    }
    Ok(p)
}

#[no_mangle]
unsafe extern "C" fn armr_live_activity_open_v1(
    runtime: *const Runtime,
    package: *const c_char,
    input: Input,
    callbacks: Callbacks,
    result: *mut *mut Live,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        armr_live_activity_open_v2(
            runtime,
            package,
            input,
            callbacks,
            std::ptr::null(),
            0,
            result,
            error,
            capacity,
        )
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_open_v2(
    runtime: *const Runtime,
    package: *const c_char,
    input: Input,
    callbacks: Callbacks,
    saved: *const u8,
    saved_size: usize,
    result: *mut *mut Live,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // Existing callers drive presentation from their owner redraw callback.
    unsafe {
        armr_live_activity_open_v3(
            runtime, package, input, callbacks, saved, saved_size, 0, result, error, capacity,
        )
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_open_v3(
    runtime: *const Runtime,
    package: *const c_char,
    input: Input,
    callbacks: Callbacks,
    saved: *const u8,
    saved_size: usize,
    worker_rendering: u32,
    result: *mut *mut Live,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    // SAFETY: all pointers originate in the owning native host; callback
    // context remains live until the activity is dropped on the same thread.
    unsafe {
        guarded(error, capacity, || {
            if result.is_null()
                || package.is_null()
                || callbacks.context.is_null()
                || worker_rendering > 1
                || saved_size > MAX_SAVED_BYTES
                || (saved_size == 0) != saved.is_null()
            {
                return Err("missing native activity parameters".into());
            }
            *result = std::ptr::null_mut();
            let runtime = NonNull::new(runtime.cast_mut()).ok_or("missing live runtime")?;
            let r = runtime.as_ref();
            let heap = NonNull::new(r.host.heap.cast_mut()).ok_or("missing live guest heap")?;
            let files = r
                .host
                .files
                .as_ref()
                .ok_or("missing guest file capabilities")?;
            let package = CStr::from_ptr(package)
                .to_str()
                .map_err(|_| "invalid activity package encoding")?;
            if package.len() > 255
                || package.split('.').count() < 2
                || package.split('.').any(|part| {
                    part.is_empty()
                        || !part.as_bytes()[0].is_ascii_alphabetic()
                        || !part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                })
                || input.width == 0
                || input.height == 0
                || input.window == 0
                || input.asset_manager == 0
            {
                return Err("invalid native activity profile or surface".into());
            }
            let internal = format!("/data/data/{package}/files");
            let external = format!("/data/Android/data/{package}/files");
            if !files.ensure_java_data_directory(&internal)
                || !files.ensure_java_data_directory(&external)
            {
                return Err("native activity private directories unavailable".into());
            }
            let mut bridge = Bridge {
                runtime: r,
                callbacks,
                heap,
            };
            let a = Pinned::new(heap, ACTIVITY_BYTES)?;
            let c = Pinned::new(heap, CALLBACK_BYTES)?;
            let size = Pinned::new(heap, 8)?;
            let p = path_block(&mut bridge, &internal)?;
            let x = path_block(&mut bridge, &external)?;
            // The incoming slice is borrowed from the trusted native owner,
            // never interpreted as guest memory. Restore into a new pinned
            // guest allocation; native_app_glue may make its actual copy.
            let restored = if saved_size != 0 {
                let p = Pinned::new(heap, saved_size)?;
                let data = std::slice::from_raw_parts(saved, saved_size);
                if !bridge.write(p.address, data) {
                    return Err("native activity restore bytes write failed".into());
                }
                Some(p)
            } else {
                None
            };
            let restored_args = restored.as_ref().map(|p| (p.address, saved_size));
            let layout = Layout {
                activity: a.address,
                callbacks: c.address,
                out_size: size.address,
            };
            let fields = Fields {
                java_vm: input.vm,
                jni_env: input.env,
                java_activity: input.clazz,
                internal_path: p.address,
                external_path: x.address,
                sdk: crate::jni::compatibility_sdk(),
                asset_manager: input.asset_manager,
                obb_path: 0,
            };
            // Android's Activity UI owner already has a real prepared looper
            // when the guest receives onCreate. Queues remain opt-in.
            input_queue_abi::prepare_activity_looper(r)?;
            let mut storage = ActivityStorage {
                blocks: vec![a, c, size, p, x],
                entered: false,
                orderly: false,
                quiesced: false,
            };
            if let Some(p) = restored {
                storage.blocks.push(p);
            }
            let binding = ActivityBinding::new(runtime, layout.activity, input)?;
            storage.entered = true;
            let activity =
                NativeActivity::create(&mut bridge, 1, layout, fields, input.entry, restored_args)
                    .map_err(|e| format!("native activity onCreate: {e:?}"))?;
            let queue_callbacks = check_callbacks(&bridge, layout, false)?;
            let mut live = Box::new(Live {
                runtime,
                callbacks,
                heap,
                owner: thread::current().id(),
                activity,
                layout,
                storage,
                binding,
                window: input.window,
                queue: None,
                queue_callbacks,
                host_focused: true,
                minimized: false,
            });
            // A finish request during onCreate or Start is analogous to a
            // real Activity finishing before the window is made available.
            // Return the actual reached phase; the owner tears it down
            // without inventing Resume, input/window creation or a frame.
            if live.finish_requested()? {
                *result = Box::into_raw(live);
                return Ok(());
            }
            for event in [Event::Start, Event::Resume] {
                live.dispatch(event, false)?;
                if live.finish_requested()? {
                    *result = Box::into_raw(live);
                    return Ok(());
                }
            }
            if queue_callbacks {
                let queue = input_queue_abi::create_queue(r)?;
                live.queue = Some(queue);
                if live.dispatch(Event::InputQueueCreated(queue), false)? != Delivery::Called {
                    return Err(
                        "native activity input queue create callback was not executed".into(),
                    );
                }
                if live.finish_requested()? {
                    *result = Box::into_raw(live);
                    return Ok(());
                }
            }
            for event in [
                Event::WindowCreated(input.window),
                Event::WindowResized(input.window, input.width, input.height),
                Event::ContentRectChanged([
                    0,
                    0,
                    i32::try_from(input.width).map_err(|_| "invalid width")?,
                    i32::try_from(input.height).map_err(|_| "invalid height")?,
                ]),
                Event::Focus(true),
            ] {
                live.dispatch(event, false)?;
                if live.finish_requested()? {
                    *result = Box::into_raw(live);
                    return Ok(());
                }
            }
            // Only owner-driven presentation requires a registered draw callback.
            // Worker profiles prove actual output through guest EGL swaps or posted
            // CPU buffers; an optional callback is a redraw *hint*, not the frame.
            live.validate_callbacks(&bridge, worker_rendering == 0)?;
            *result = Box::into_raw(live);
            Ok(())
        })
    }
}

#[no_mangle]
unsafe extern "C" fn armr_live_activity_worker_redraw_hint_v1(
    live: *mut Live,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_mut().ok_or("missing live native activity")?;
            if live.window_flags() != 3 {
                return Err("native activity worker redraw hint while inactive".into());
            }
            live.dispatch(Event::WindowRedraw(live.window), false)?;
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_draw_v1(
    live: *mut Live,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_mut().ok_or("missing live native activity")?;
            if live.window_flags() != 3 {
                return Err("native activity owner redraw while inactive".into());
            }
            if live.dispatch(Event::WindowRedraw(live.window), true)? != Delivery::Called {
                return Err("native activity draw callback was not executed".into());
            }
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_motion_v1(
    live: *mut Live,
    action: i32,
    x: f32,
    y: f32,
    time_ns: i64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_ref().ok_or("missing live native activity")?;
            if let Some(queue) = live.input_queue()? {
                input_queue_abi::push_motion(live.runtime.as_ref(), queue, action, x, y, time_ns)?;
            }
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_contact_v1(
    live: *mut Live,
    action: i32,
    device: i64,
    finger: i64,
    x: f32,
    y: f32,
    pressure: f32,
    time: i64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_ref().ok_or("missing live native activity")?;
            if let Some(q) = live.input_queue()? {
                input_queue_abi::touch(
                    live.runtime.as_ref(),
                    q,
                    action,
                    input_queue_abi::TouchSample {
                        device,
                        finger,
                        x,
                        y,
                        pressure,
                    },
                    time,
                )?;
            }
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_gamepad_v1(
    live: *mut Live,
    sample: *const input_queue_abi::GamepadReport,
    time: i64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let l = live.as_ref().ok_or("missing native Activity")?;
            let s = sample.as_ref().ok_or("missing gamepad snapshot")?;
            if let Some(q) = l.input_queue()? {
                input_queue_abi::gamepad_sample(l.runtime.as_ref(), q, *s, time)?;
            }
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_key_v1(
    live: *mut Live,
    action: i32,
    keycode: i32,
    time_ns: i64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_ref().ok_or("missing live native activity")?;
            if let Some(queue) = live.input_queue()? {
                input_queue_abi::push_key(live.runtime.as_ref(), queue, action, keycode, time_ns)?;
            }
            Ok(())
        })
    }
}
// Cancel only actual held keys before inactive state, while the old
// consumer remains active. Pointer cancel arrives through ordered host input.
#[no_mangle]
unsafe extern "C" fn armr_live_activity_cancel_keys_v1(
    live: *mut Live,
    time_ns: i64,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_ref().ok_or("missing live native activity")?;
            if let Some(queue) = live.input_queue()? {
                input_queue_abi::cancel_held_keys(live.runtime.as_ref(), queue, time_ns)?;
            }
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_window_state_v1(
    live: *mut Live,
    action: u32,
    flags: *mut u32,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_mut().ok_or("missing live native activity")?;
            let out = flags.as_mut().ok_or("missing activity state result")?;
            *out = live.host_window_state(action)?;
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_pending_input_v1(
    live: *mut Live,
    outstanding: *mut usize,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_ref().ok_or("missing live native activity")?;
            let out = outstanding
                .as_mut()
                .ok_or("missing native input count result")?;
            if live.owner != thread::current().id() {
                return Err("native activity input belongs to its load thread".into());
            }
            *out = match live.queue {
                Some(queue) => input_queue_abi::outstanding(live.runtime.as_ref(), queue)?,
                None => 0,
            };
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_finish_requested_v1(
    live: *mut Live,
    requested: *mut u32,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_ref().ok_or("missing live native activity")?;
            let out = requested.as_mut().ok_or("missing native finish result")?;
            *out = u32::from(live.finish_requested()?);
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_save_v1(
    live: *mut Live,
    output: *mut u8,
    output_capacity: usize,
    output_size: *mut usize,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_mut().ok_or("missing live native activity")?;
            let size = output_size
                .as_mut()
                .ok_or("missing native saved-state size")?;
            *size = 0;
            // Never call a guest twice to discover its result length. The owner
            // supplies the complete bounded host buffer before the callback.
            if output.is_null()
                || output_capacity != MAX_SAVED_BYTES
                || live.activity.phase() != Phase::Resumed
                || live.finish_requested()?
            {
                return Err(
                    "native saved-state request is unavailable in this phase or buffer".into(),
                );
            }
            match live.dispatch(Event::SaveInstanceState, false)? {
                Delivery::NotRegistered => Ok(()),
                Delivery::Saved(bytes) => {
                    if bytes.len() > output_capacity {
                        return Err("native saved-state exceeds owner buffer".into());
                    }
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), output, bytes.len());
                    *size = bytes.len();
                    Ok(())
                }
                Delivery::FinalProcessExit | Delivery::Called => {
                    Err("unexpected native saved-state result".into())
                }
            }
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_finish_v1(
    live: *mut Live,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe { armr_live_activity_finish_v2(live, 0, error, capacity) }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_finish_v2(
    live: *mut Live,
    terminal: u32,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            if terminal > 1 {
                return Err("invalid terminal close mode".into());
            }
            let live = live.as_mut().ok_or("missing live native activity")?;
            live.check_owner()?;
            let (window, queue, focused) = live.activity.resources();
            let consumer = if terminal != 0 {
                match queue {
                    Some(q) => input_queue_abi::final_consumer(live.runtime.as_ref(), q)?,
                    None => None,
                }
            } else {
                None
            };
            if focused {
                live.dispatch(Event::Focus(false), false)?;
            }
            if live.activity.phase() == Phase::Resumed {
                live.dispatch(Event::Pause, false)?;
            }
            if let Some(queue) = queue {
                if live.queue != Some(queue)
                    || live.dispatch(Event::InputQueueDestroyed(queue), false)? != Delivery::Called
                {
                    return Err(
                        "native activity input queue destroy callback was not executed".into(),
                    );
                }
                input_queue_abi::destroy_queue(live.runtime.as_ref(), queue);
                live.queue = None;
            }
            if let Some(window) = window {
                live.dispatch(Event::WindowDestroyed(window), false)?;
            }
            if matches!(live.activity.phase(), Phase::Started | Phase::Paused) {
                live.dispatch(Event::Stop, false)?;
            }
            input_queue_abi::arm_final_consumer(live.runtime.as_ref(), consumer)?;
            if live.dispatch(Event::Destroy, false)? == Delivery::FinalProcessExit && terminal == 0
            {
                return Err("guest process ended during activity recreation".into());
            }
            live.binding.unbind();
            live.storage.orderly = true;
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_mark_quiesced_v1(
    live: *mut Live,
    error: *mut c_char,
    capacity: usize,
) -> c_int {
    unsafe {
        guarded(error, capacity, || {
            let live = live.as_mut().ok_or("missing live native activity")?;
            live.check_owner()?;
            if live.activity.phase() != Phase::Destroyed
                || !live.storage.orderly
                || live.binding.bound
                || live.runtime.as_ref().host.workers()?.count(false) != 0
                || live.runtime.as_ref().host.workers()?.count(true) != 0
            {
                return Err(
                    "native activity owner cannot prove destroyed worker quiescence".into(),
                );
            }
            live.storage.quiesced = true;
            Ok(())
        })
    }
}
#[no_mangle]
unsafe extern "C" fn armr_live_activity_drop_v1(live: *mut Live) {
    if !live.is_null() {
        // No guest callbacks during cancellation/destruction.
        let mut owned = unsafe { Box::from_raw(live) };
        owned.activity.cancel();
    }
}
