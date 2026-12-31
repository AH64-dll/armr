//! AArch64 Android (LP64, little-endian) ANativeActivity guest ABI.
//! Each callback executes on the activity's owner thread at a safe point.
//! No guest pointer is ever called with the host ABI.
use super::{Activity, Event, LifecycleError, Phase};
pub const ACTIVITY_BYTES: usize = 80;
/// Android window decor for ARMR's private guest display. Its content surface
/// has no system status bar. This is *not* a request to alter host desktop
/// fullscreen, locks, output capture, focus, or power policy.
#[derive(Default, Clone, Copy)]
pub struct GuestWindowDecor(u32);
impl GuestWindowDecor {
    pub const FULLSCREEN: u32 = 0x400;
    pub fn bits(self) -> u32 {
        self.0
    }
    pub fn update(&mut self, add: u32, remove: u32) -> Result<(), &'static str> {
        let mask = add | remove;
        if mask & !Self::FULLSCREEN != 0 {
            return Err("unsupported NativeActivity window decor flags");
        }
        // AOSP forwards values=add, mask=add|remove. A bit in both is set.
        self.0 = (self.0 & !mask) | add;
        Ok(())
    }
}
pub const CALLBACK_BYTES: usize = 16 * 8;
pub const MAX_SAVED_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug)]
pub struct Fields {
    pub java_vm: u64,
    pub jni_env: u64,
    pub java_activity: u64,
    pub internal_path: u64,
    pub external_path: u64,
    pub sdk: i32,
    pub asset_manager: u64,
    pub obb_path: u64,
}
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub activity: u64,
    pub callbacks: u64,
    pub out_size: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbiError {
    Layout,
    Memory,
    InvalidCode,
    StaleCode,
    StaleData,
    ChangedHeader,
    GuestFault,
    /// Non-returning, clean guest process exit observed by the host, not a returned callback.
    GuestProcessExit,
    Cancelled,
    State,
    Lifecycle(LifecycleError),
    SavedState,
}
impl From<LifecycleError> for AbiError {
    fn from(e: LifecycleError) -> Self {
        Self::Lifecycle(e)
    }
}
#[derive(Clone, Copy, Debug)]
struct Bound {
    pc: u64,
    id: u64,
}
/// These methods are implemented by an owning session. Code identity must
/// change when executable contents are replaced, and stay stable throughout
/// a call. Data identity identifies the allocation, not its mutable contents.
pub trait Host {
    fn read(&self, at: u64, dst: &mut [u8]) -> bool;
    fn write(&mut self, at: u64, src: &[u8]) -> bool;
    fn data_id(&self, at: u64, len: usize) -> Option<u64>;
    fn code_id(&self, pc: u64) -> Option<u64>;
    fn call_guest(&mut self, pc: u64, args: &[u64]) -> Result<u64, AbiError>;
    /// Provide a borrowed, read-only LP64 ARect (four little-endian signed
    /// i32s) during one real callback. A host without that binding refuses.
    fn call_content_rect(
        &mut self,
        _pc: u64,
        _activity: u64,
        _rect: [i32; 4],
    ) -> Result<(), AbiError> {
        Err(AbiError::Layout)
    }
    /// Copy from an actual owned guest malloc allocation, then free exactly
    /// it. Must not act on a host address, interior pointer or oversize range.
    fn take_saved(&mut self, at: u64, size: usize) -> Result<Vec<u8>, AbiError>;
}
#[derive(Debug, PartialEq, Eq)]
pub enum Delivery {
    NotRegistered,
    Called,
    FinalProcessExit,
    Saved(Vec<u8>),
}
pub struct NativeActivity {
    state: Activity,
    layout: Layout,
    owner: u64,
    ids: [u64; 3],
    header: [u8; ACTIVITY_BYTES],
    bound: [Option<Bound>; 16],
    terminal: bool,
}
fn aligned(addr: u64, size: usize) -> Option<std::ops::Range<u64>> {
    (addr != 0 && addr % 8 == 0).then_some(())?;
    Some(addr..addr.checked_add(size as u64)?)
}
fn overlap(a: &std::ops::Range<u64>, b: &std::ops::Range<u64>) -> bool {
    a.start < b.end && b.start < a.end
}
impl Layout {
    pub fn header(self, f: Fields) -> Result<[u8; ACTIVITY_BYTES], AbiError> {
        let a = aligned(self.activity, ACTIVITY_BYTES).ok_or(AbiError::Layout)?;
        let c = aligned(self.callbacks, CALLBACK_BYTES).ok_or(AbiError::Layout)?;
        let o = aligned(self.out_size, 8).ok_or(AbiError::Layout)?;
        if overlap(&a, &c)
            || overlap(&a, &o)
            || overlap(&c, &o)
            || f.sdk < 1
            || f.java_vm == 0
            || f.jni_env == 0
            || f.java_activity == 0
            || f.internal_path == 0
        {
            return Err(AbiError::Layout);
        }
        let mut result = [0; ACTIVITY_BYTES];
        // Six LP64 pointers; one 32-bit SDK with pad; instance, assetManager, obbPath.
        for (at, v) in [
            (0, self.callbacks),
            (8, f.java_vm),
            (16, f.jni_env),
            (24, f.java_activity),
            (32, f.internal_path),
            (40, f.external_path),
            (64, f.asset_manager),
            (72, f.obb_path),
        ] {
            result[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
        result[48..52].copy_from_slice(&f.sdk.to_le_bytes());
        Ok(result)
    }
}
fn bind(host: &impl Host, pc: u64) -> Result<Bound, AbiError> {
    if pc == 0 || pc % 4 != 0 {
        return Err(AbiError::InvalidCode);
    }
    Ok(Bound {
        pc,
        id: host
            .code_id(pc)
            .filter(|n| *n != 0)
            .ok_or(AbiError::InvalidCode)?,
    })
}
impl NativeActivity {
    /// Caller allocates the three non-overlapping data regions. Any error
    /// after guest entry is terminal for this attempted instance: never
    /// retry onCreate with guest side effects or old allocations.
    pub fn create(
        host: &mut impl Host,
        owner: u64,
        layout: Layout,
        fields: Fields,
        on_create: u64,
        saved: Option<(u64, usize)>,
    ) -> Result<Self, AbiError> {
        let header = layout.header(fields)?;
        let check = |at, len| {
            host.data_id(at, len)
                .filter(|i| *i != 0)
                .ok_or(AbiError::Memory)
        };
        let ids = [
            check(layout.activity, ACTIVITY_BYTES)?,
            check(layout.callbacks, CALLBACK_BYTES)?,
            check(layout.out_size, 8)?,
        ];
        let (p, n) = saved.unwrap_or((0, 0));
        if n > MAX_SAVED_BYTES
            || (n != 0 && (p == 0 || host.data_id(p, n).is_none()))
            || (n == 0 && p != 0)
        {
            return Err(AbiError::SavedState);
        }
        let function = bind(host, on_create)?;
        if !host.write(layout.callbacks, &[0; CALLBACK_BYTES])
            || !host.write(layout.activity, &header)
            || !host.write(layout.out_size, &0u64.to_le_bytes())
        {
            return Err(AbiError::Memory);
        }
        host.call_guest(function.pc, &[layout.activity, p, n as u64])?;
        let mut instance = Self {
            layout,
            owner,
            header,
            ids,
            bound: [None; 16],
            state: Activity::new(owner),
            terminal: false,
        };
        instance.refresh(host)?;
        instance.state.transition(owner, Event::Create)?;
        Ok(instance)
    }
    pub fn phase(&self) -> Phase {
        self.state.phase()
    }
    pub fn cancelled(&self) -> bool {
        self.terminal
    }
    /// Immediate Stop/cancel is **not** the background onStop callback. No
    /// additional app code, including destructors, is called on cancellation.
    pub fn cancel(&mut self) {
        self.terminal = true;
    }
    fn refresh(&mut self, host: &impl Host) -> Result<(), AbiError> {
        let l = self.layout;
        for ((p, n), id) in [
            (l.activity, ACTIVITY_BYTES),
            (l.callbacks, CALLBACK_BYTES),
            (l.out_size, 8),
        ]
        .into_iter()
        .zip(self.ids)
        {
            if host.data_id(p, n) != Some(id) {
                return Err(AbiError::StaleData);
            }
        }
        let mut hdr = [0; ACTIVITY_BYTES];
        let mut callbacks = [0; CALLBACK_BYTES];
        if !host.read(l.activity, &mut hdr) || !host.read(l.callbacks, &mut callbacks) {
            return Err(AbiError::Memory);
        }
        // Guest may freely update instance (offset 56), not framework-managed fields.
        if hdr[..52] != self.header[..52] || hdr[64..] != self.header[64..] {
            return Err(AbiError::ChangedHeader);
        }
        let mut staged = [None; 16];
        for (i, w) in callbacks.chunks_exact(8).enumerate() {
            let pc = u64::from_le_bytes(w.try_into().expect("slot width"));
            if pc == 0 {
                continue;
            }
            let target = bind(host, pc)?;
            if self.bound[i].is_some_and(|old| old.pc == pc && old.id != target.id) {
                return Err(AbiError::StaleCode);
            }
            staged[i] = Some(target);
        }
        self.bound = staged;
        Ok(())
    }
    /// A failed ABI validation or guest fault poisons the instance. A host
    /// submitting an invalid lifecycle event does not alter its state.
    pub fn dispatch(
        &mut self,
        host: &mut impl Host,
        from: u64,
        event: Event,
    ) -> Result<Delivery, AbiError> {
        if self.terminal {
            return Err(AbiError::Cancelled);
        }
        let mut next = self.state;
        next.transition(from, event)?;
        if event == Event::Create {
            return Err(AbiError::State);
        }
        let call = self.deliver(host, event);
        match call {
            Ok(d) => {
                self.state = next;
                if event == Event::Destroy {
                    self.terminal = true;
                }
                Ok(d)
            }
            Err(AbiError::GuestProcessExit) if event == Event::Destroy => {
                self.state = next;
                self.terminal = true;
                Ok(Delivery::FinalProcessExit)
            }
            Err(e) => {
                self.terminal = true;
                Err(e)
            }
        }
    }
    fn deliver(&mut self, host: &mut impl Host, event: Event) -> Result<Delivery, AbiError> {
        self.refresh(host)?;
        let (slot, arg) = match event {
            Event::Create => return Err(AbiError::State),
            Event::Start => (0, None),
            Event::Resume => (1, None),
            Event::SaveInstanceState => (2, Some(self.layout.out_size)),
            Event::Pause => (3, None),
            Event::Stop => (4, None),
            Event::Destroy => (5, None),
            Event::Focus(v) => (6, Some(v as u64)),
            Event::WindowCreated(w) => (7, Some(w)),
            Event::WindowResized(w, _, _) => (8, Some(w)),
            Event::WindowRedraw(w) => (9, Some(w)),
            Event::WindowDestroyed(w) => (10, Some(w)),
            Event::InputQueueCreated(q) => (11, Some(q)),
            Event::InputQueueDestroyed(q) => (12, Some(q)),
            Event::ContentRectChanged(_) => (13, None),
            Event::ConfigurationChanged => (14, None),
            Event::LowMemory => (15, None),
        };
        let Some(target) = self.bound[slot] else {
            return Ok(Delivery::NotRegistered);
        };
        if let Event::ContentRectChanged(rect) = event {
            host.call_content_rect(target.pc, self.layout.activity, rect)?;
            return Ok(Delivery::Called);
        }
        if event == Event::SaveInstanceState
            && !host.write(self.layout.out_size, &0u64.to_le_bytes())
        {
            return Err(AbiError::Memory);
        }
        let args = [self.layout.activity, arg.unwrap_or(0)];
        let result = host.call_guest(target.pc, &args[..1 + usize::from(arg.is_some())])?;
        if event == Event::SaveInstanceState {
            if host.data_id(self.layout.out_size, 8) != Some(self.ids[2]) {
                return Err(AbiError::StaleData);
            }
            let mut out = [0; 8];
            if !host.read(self.layout.out_size, &mut out) {
                return Err(AbiError::Memory);
            }
            let n = usize::try_from(u64::from_le_bytes(out))
                .ok()
                .filter(|n| *n <= MAX_SAVED_BYTES)
                .ok_or(AbiError::SavedState)?;
            if result == 0 {
                return if n == 0 {
                    Ok(Delivery::Saved(Vec::new()))
                } else {
                    Err(AbiError::SavedState)
                };
            }
            let state = host.take_saved(result, n)?;
            if state.len() != n {
                return Err(AbiError::SavedState);
            }
            return Ok(Delivery::Saved(state));
        }
        Ok(Delivery::Called)
    }
    pub fn resources(&self) -> (Option<u64>, Option<u64>, bool) {
        (
            self.state.window(),
            self.state.queue(),
            self.state.focused(),
        )
    }
    pub fn accepts_pointer_input(&self) -> bool {
        !self.terminal && self.state.accepts_pointer_input()
    }
    pub fn owner(&self) -> u64 {
        self.owner
    }
}
