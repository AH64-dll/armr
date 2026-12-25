//! Narrow, single-thread EGL ES2/ANativeWindow import service. Virtual Android
//! handles never contain a host pointer. Successful creation, binding, queries,
//! presentation and destruction are backed by actual EGL calls on the worker.
//! No shared contexts, CPU surface locks, alternate configs or unsupported APIs
//! are silently treated as working. A pbuffer target is explicitly offscreen.
use crate::draw::{DrawApi, DrawError, ObjectIo, Objects};
use crate::gles::{DispatchError as GlDispatch, ScalarApi, ScalarGles};
use crate::session::{InitError, Session, SessionApi, Target};
use crate::{AngleApi, Blit, GfxError, PresentPath, Presenter, Probe};

#[repr(C)]
pub struct QueryApi {
    pub version: u32,
    pub size: u32,
    pub attribute: unsafe extern "C" fn(usize, usize, i32, *mut i32) -> i32,
    pub surface: unsafe extern "C" fn(usize, usize, i32, *mut i32) -> i32,
}
#[repr(C)]
pub struct ControlApi {
    pub version: u32,
    pub size: u32,
    pub configs: unsafe extern "C" fn(usize, u32, u32, *mut usize, u32, *mut u32) -> i32,
    pub context: unsafe extern "C" fn(usize, usize, i32, *mut i32) -> i32,
    pub swap_interval: unsafe extern "C" fn(usize, i32) -> i32,
    pub wait: unsafe extern "C" fn(u32, i32) -> i32,
    pub release_thread: unsafe extern "C" fn() -> i32,
    pub vendor: unsafe extern "C" fn(usize, *mut u8, usize, *mut u32) -> i32,
}
#[derive(Clone, Copy, Debug)]
pub enum Output {
    Int(u64, i32),
    Handle(u64, u64),
}
/// LP64, little-endian guest values. Implement `outputs` by checking every
/// complete writable range first, and only then writing the supplied values.
pub trait GuestIo {
    fn int(&self, addr: u64) -> Option<i32>;
    fn outputs(&mut self, writes: &[Output]) -> bool;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Memory,
    HandleSpace,
    Backend(GfxError),
    Setup(InitError),
    Egl(u32),
}
const OK: u32 = 0x3000;
const NOT_INIT: u32 = 0x3001;
const ACCESS: u32 = 0x3002;
const ALLOC: u32 = 0x3003;
const BAD_ATTR: u32 = 0x3004;
const BAD_CFG: u32 = 0x3005;
const BAD_CTX: u32 = 0x3006;
const BAD_DPY: u32 = 0x3008;
const BAD_MATCH: u32 = 0x3009;
const BAD_WIN: u32 = 0x300b;
const PARAM: u32 = 0x300c;
const BAD_SURF: u32 = 0x300d;
const NONE: i32 = 0x3038;
const WIDTH: i32 = 0x3057;
const HEIGHT: i32 = 0x3056;
const VISUAL: i32 = 0x302e;
const SURF_TYPE: i32 = 0x3033;
const RENDERABLE: i32 = 0x3040;
const CTX_VERSION: i32 = 0x3098;
pub const IMPORTS: &[&str] = &[
    "eglGetDisplay",
    "eglInitialize",
    "eglBindAPI",
    "eglChooseConfig",
    "eglGetConfigAttrib",
    "eglCreateWindowSurface",
    "eglCreateContext",
    "eglMakeCurrent",
    "eglQuerySurface",
    "eglGetCurrentDisplay",
    "eglGetCurrentContext",
    "eglGetCurrentSurface",
    "eglSwapBuffers",
    "eglDestroyContext",
    "eglDestroySurface",
    "eglTerminate",
    "eglGetError",
    "eglGetConfigs",
    "eglCreatePbufferSurface",
    "eglQueryContext",
    "eglSwapInterval",
    "eglReleaseThread",
    "eglWaitClient",
    "eglWaitGL",
    "eglWaitNative",
    "ANativeWindow_setBuffersGeometry",
    "ANativeWindow_acquire",
    "ANativeWindow_release",
    "ANativeWindow_query",
    "ANativeWindow_getFormat",
    "ANativeWindow_getWidth",
    "ANativeWindow_getHeight",
    "ANativeWindow_lock",
    "ANativeWindow_unlockAndPost",
];
#[derive(Clone, Copy)]
pub struct DrawRegisters {
    pub gp: [u64; 8],
    pub fp: [u32; 4],
    pub sp: u64,
}
pub struct GuestEgl<'a> {
    ses: Session<'a>,
    query: &'a QueryApi,
    gl: &'a ScalarApi,
    target: Target,
    win: u64,
    window_refs: u16,
    d: u64,
    configs: Vec<(u64, usize)>,
    control: Option<&'a ControlApi>,
    explicit_pbuffer: bool,
    surface_config: u64,
    context_config: u64,
    egl_strings: [Option<(crate::strings::Pin, Vec<u8>)>; 4],
    s: u64,
    c: u64,
    last: u32,
    objects: Objects,
    strings: crate::strings::Cache,
    gl_errors: [u32; 8],
    initialize_draw: bool,
    presenter: Presenter,
    last_probe: Option<Probe>,
}
impl<'a> GuestEgl<'a> {
    /// # Safety
    /// All tables must be from one trusted, linked native adapter and live
    /// for 'a. The display and native window must meet Session::open ownership
    /// requirements: one dedicated thread and exclusive session display.
    /// `window` is a nonzero guest token, never a native pointer.
    pub unsafe fn new(
        api: &'a SessionApi,
        gfx: &'a AngleApi,
        query: &'a QueryApi,
        gl: &'a ScalarApi,
        target: Target,
        window: u64,
    ) -> Result<Self, Error> {
        if api.version != 1
            || api.size as usize != std::mem::size_of::<SessionApi>()
            || gfx.version != 1
            || gfx.size as usize != std::mem::size_of::<AngleApi>()
            || query.version != 1
            || query.size as usize != std::mem::size_of::<QueryApi>()
            || gl.version != 1
            || gl.size as usize != std::mem::size_of::<ScalarApi>()
        {
            return Err(Error::Setup(InitError::Abi));
        }
        if window == 0 {
            return Err(Error::Egl(BAD_WIN));
        }
        target.parts().map_err(Error::Setup)?;
        Ok(Self {
            ses: Session::empty(api, gfx),
            query,
            gl,
            target,
            win: window,
            window_refs: 0,
            d: 0,
            configs: Vec::new(),
            control: None,
            explicit_pbuffer: false,
            surface_config: 0,
            context_config: 0,
            egl_strings: Default::default(),
            s: 0,
            c: 0,
            last: OK,
            objects: Objects::default(),
            strings: crate::strings::Cache::default(),
            gl_errors: [0; 8],
            initialize_draw: false,
            presenter: Presenter::default(),
            last_probe: None,
        })
    }
    /// # Safety
    /// Supply the optional immutable table from the same trusted native adapter,
    /// before acquiring this session's exclusive EGL display.
    pub unsafe fn install_control(&mut self, api: &'a ControlApi) -> Result<(), Error> {
        if api.version != 1
            || api.size as usize != std::mem::size_of::<ControlApi>()
            || self.d != 0
            || self.control.is_some()
        {
            return Err(Error::Setup(InitError::Abi));
        }
        self.control = Some(api);
        Ok(())
    }
    fn token(&mut self) -> Result<u64, Error> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0x474c_0000_0000_0001);
        loop {
            let token = NEXT
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |x| x.checked_add(1))
                .map_err(|_| Error::HandleSpace)?;
            if token != self.win {
                return Ok(token);
            }
        }
    }
    pub fn successful_swaps(&self) -> u64 {
        self.presenter.successful_swaps()
    }
    pub fn last_probe(&self) -> Option<Probe> {
        self.last_probe
    }
    fn display(&self, d: u64, init: bool) -> Result<(), Error> {
        if self.d == 0 || d != self.d {
            return Err(Error::Egl(BAD_DPY));
        }
        if init && !self.ses.initialized {
            return Err(Error::Egl(NOT_INIT));
        }
        Ok(())
    }
    fn cfg(&self, h: u64) -> Result<usize, Error> {
        self.configs
            .iter()
            .find(|(token, _)| *token == h)
            .map(|(_, n)| *n)
            .ok_or(Error::Egl(BAD_CFG))
    }
    fn load_configs(&mut self, pb: bool, visual: u32) -> Result<(), Error> {
        if !self.configs.is_empty() {
            return Ok(());
        }
        let mut native = [0usize; 64];
        let mut n = 0;
        // SAFETY: authenticated native table, live display, bounded out storage.
        if let Some(control) = self.control {
            if unsafe {
                (control.configs)(
                    self.ses.d,
                    u32::from(pb),
                    visual,
                    native.as_mut_ptr(),
                    64,
                    &mut n,
                )
            } == 0
            {
                return Err(Error::Egl(BAD_CFG));
            }
        } else {
            native[0] = unsafe { (self.ses.api.config)(self.ses.d, u32::from(pb), visual) };
            if native[0] == 0 {
                return Err(Error::Egl(BAD_CFG));
            }
            n = 1;
        }
        if n == 0 || n > 64 || native[..n as usize].contains(&0) {
            return Err(Error::Setup(InitError::Abi));
        }
        let mut result = Vec::new();
        for &c in &native[..n as usize] {
            if result.iter().any(|(_, v)| *v == c) {
                return Err(Error::Setup(InitError::Abi));
            }
            result.push((self.token()?, c));
        }
        self.configs = result;
        Ok(())
    }
    fn surf(&self, h: u64) -> Result<(), Error> {
        if self.s != 0 && self.s == h {
            Ok(())
        } else {
            Err(Error::Egl(BAD_SURF))
        }
    }
    fn ctx(&self, h: u64) -> Result<(), Error> {
        if self.c != 0 && self.c == h {
            Ok(())
        } else {
            Err(Error::Egl(BAD_CTX))
        }
    }
    fn attrs(io: &impl GuestIo, p: u64) -> Result<Vec<(i32, i32)>, Error> {
        let mut a = Vec::new();
        if p == 0 {
            return Ok(a);
        }
        for i in 0..=64u64 {
            let at = p.checked_add(i * 8).ok_or(Error::Memory)?;
            let key = io.int(at).ok_or(Error::Memory)?;
            if key == NONE {
                return Ok(a);
            }
            if i == 64 {
                return Err(Error::Egl(BAD_ATTR));
            }
            let val = io
                .int(at.checked_add(4).ok_or(Error::Memory)?)
                .ok_or(Error::Memory)?;
            if a.iter().any(|(k, _)| *k == key) {
                return Err(Error::Egl(BAD_ATTR));
            }
            a.push((key, val));
        }
        Err(Error::Egl(BAD_ATTR))
    }
    fn emit(io: &mut impl GuestIo, w: &[Output]) -> Result<(), Error> {
        if io.outputs(w) {
            Ok(())
        } else {
            Err(Error::Memory)
        }
    }
    fn attr(&self, native: usize, key: i32) -> Result<i32, Error> {
        // Android window HAL format, not an X11 visual ID. This adapter selects
        // normalized RGBA8 windows; the native platform visual stays private.
        if key == VISUAL {
            return Ok(1);
        }
        // An explicitly headless worker uses a pbuffer as the backing for
        // its guest window. Expose only the supported guest window route.
        if key == SURF_TYPE {
            return Ok(
                if matches!(self.target, Target::MesaPbuffer { .. }) && self.control.is_some() {
                    5
                } else {
                    4
                },
            );
        }
        let mut v = 0;
        // SAFETY: only reached after initialisation/config selection; valid output slot.
        if unsafe { (self.query.attribute)(self.ses.d, native, key, &mut v) } == 0 {
            return Err(Error::Egl(BAD_ATTR));
        }
        Ok(if matches!(key, RENDERABLE | 0x3042) {
            v & 4
        } else {
            v
        })
    }
    fn extent(&self, key: i32) -> Result<i32, Error> {
        if self.s == 0 {
            return Err(Error::Egl(BAD_SURF));
        }
        if !matches!(key, WIDTH | HEIGHT) {
            return Err(Error::Egl(BAD_ATTR));
        }
        let mut n = 0;
        // SAFETY: s is a live surface as long as its guest token is issued.
        if unsafe { (self.query.surface)(self.ses.d, self.ses.s, key, &mut n) } == 0 || n <= 0 {
            return Err(Error::Egl(BAD_SURF));
        }
        Ok(n)
    }
    fn int_output(io: &mut impl GuestIo, p: u64, v: i32) -> Result<(), Error> {
        if p == 0 {
            return Err(Error::Egl(PARAM));
        }
        Self::emit(io, &[Output::Int(p, v)])
    }
    /// Supply a visible `Blit` when selecting the Windows fallback; on a
    /// headless fixture the explicitly in-memory target is test evidence only.
    pub fn dispatch(
        &mut self,
        name: &str,
        x: [u64; 5],
        io: &mut impl GuestIo,
        path: PresentPath,
        target: Option<&mut dyn Blit>,
    ) -> Result<u64, Error> {
        if name == "eglSwapBuffers" {
            self.last_probe = None;
        }
        match self.call(name, x, io, path, target) {
            Err(Error::Egl(_)) if name.starts_with("ANativeWindow_") => Ok((-22i32) as u32 as u64),
            Err(Error::Egl(code)) => {
                self.last = code;
                Ok(0)
            }
            other => other,
        }
    }
    fn call(
        &mut self,
        name: &str,
        x: [u64; 5],
        io: &mut impl GuestIo,
        path: PresentPath,
        target: Option<&mut dyn Blit>,
    ) -> Result<u64, Error> {
        let [k0, k1, k2, k3, k4] = x;
        let api = self.ses.api;
        let (k, nd, nw, visual, w, h) = self.target.parts().map_err(Error::Setup)?;
        match name {
            "eglGetDisplay" => {
                if k0 != 0 {
                    return Err(Error::Egl(PARAM));
                }
                if self.d == 0 {
                    // SAFETY: exact target and exclusive display per constructor.
                    if unsafe { (api.thread_idle)() } == 0 {
                        return Err(Error::Egl(ACCESS));
                    }
                    self.ses.d = unsafe { (api.display)(k, nd) };
                    if self.ses.d == 0 {
                        return Err(Error::Egl(BAD_DPY));
                    }
                    self.d = self.token()?;
                }
                return Ok(self.d);
            }
            "eglGetError" => return Ok(std::mem::replace(&mut self.last, OK) as u64),
            "eglGetCurrentDisplay" => return Ok(if self.ses.bound { self.d } else { 0 }),
            "eglGetCurrentContext" => return Ok(if self.ses.bound { self.c } else { 0 }),
            "eglGetCurrentSurface" => {
                if !matches!(k0, 0x3059 | 0x305a) {
                    return Err(Error::Egl(PARAM));
                }
                return Ok(if self.ses.bound { self.s } else { 0 });
            }
            "eglBindAPI" => {
                if k0 != 0x30a0 {
                    return Err(Error::Egl(PARAM));
                }
                // SAFETY: binds GLES on the dedicated host worker thread.
                return if unsafe { (api.bind_gles)() } != 0 {
                    Ok(1)
                } else {
                    Err(Error::Egl(ACCESS))
                };
            }
            "eglReleaseThread" | "eglWaitClient" | "eglWaitGL" | "eglWaitNative" => {
                let control = self.control.ok_or(Error::Unsupported)?;
                let ok = if name == "eglReleaseThread" {
                    // SAFETY: only the dedicated owner thread can dispatch here.
                    let ok = unsafe { (control.release_thread)() } != 0;
                    if ok {
                        self.ses.bound = false;
                    }
                    ok
                } else {
                    let mode = match name {
                        "eglWaitClient" => 1,
                        "eglWaitGL" => 2,
                        _ => 3,
                    };
                    if mode == 3 && k0 as u32 != 0x305b {
                        return Err(Error::Egl(PARAM));
                    }
                    if !self.ses.bound || self.ses.current().is_err() {
                        return Err(Error::Egl(BAD_CTX));
                    }
                    (unsafe { (control.wait)(mode, k0 as i32) }) != 0
                };
                return if ok { Ok(1) } else { Err(Error::Egl(ACCESS)) };
            }
            "ANativeWindow_acquire" | "ANativeWindow_release" => {
                if k0 != self.win {
                    return Err(Error::Unsupported);
                }
                self.window_refs = if name == "ANativeWindow_acquire" {
                    self.window_refs.checked_add(1)
                } else {
                    self.window_refs.checked_sub(1)
                }
                .ok_or(Error::HandleSpace)?;
                // The guest reference never closes the borrowed native host window.
                return Ok(0);
            }
            "ANativeWindow_query" => {
                if k0 != self.win || k2 == 0 {
                    return Ok((-22i32) as u32 as u64);
                }
                let val = match k1 as u32 {
                    3 => 1,
                    key @ 0..=1 if self.s != 0 && !self.explicit_pbuffer => {
                        self.extent(if key == 0 { WIDTH } else { HEIGHT })?
                    }
                    _ => return Ok((-95i32) as u32 as u64),
                };
                Self::int_output(io, k2, val)?;
                return Ok(0);
            }
            "ANativeWindow_lock" | "ANativeWindow_unlockAndPost" => {
                return Ok((-38i32) as u32 as u64)
            }
            "ANativeWindow_setBuffersGeometry" => {
                if k0 != self.win {
                    return Ok((-22i32) as u32 as u64);
                }
                if !matches!(k3 as u32, 0 | 1) {
                    return Ok((-95i32) as u32 as u64);
                }
                // The fixed native surface is not resized on an unrelated request.
                let unchanged = k1 == 0 && k2 == 0
                    || (self.s != 0 && !self.explicit_pbuffer)
                        && self.extent(WIDTH)? as u64 == k1
                        && self.extent(HEIGHT)? as u64 == k2;
                return Ok(if unchanged { 0 } else { (-95i32) as u32 as u64 });
            }
            "ANativeWindow_getFormat" | "ANativeWindow_getWidth" | "ANativeWindow_getHeight" => {
                if k0 != self.win {
                    return Ok((-22i32) as u32 as u64);
                }
                return Ok(match name {
                    "ANativeWindow_getFormat" => 1,
                    _ if self.s == 0 || self.explicit_pbuffer => (-95i32) as u32 as u64,
                    "ANativeWindow_getWidth" => self.extent(WIDTH)? as u64,
                    _ => self.extent(HEIGHT)? as u64,
                });
            }
            _ => {}
        }
        if !IMPORTS.contains(&name) {
            return Err(Error::Unsupported);
        }
        self.display(k0, !matches!(name, "eglInitialize" | "eglTerminate"))?;
        if name == "eglTerminate" && !self.ses.initialized {
            return Ok(1);
        }
        // SAFETY: inside this dispatcher every driver call receives internal handles
        // acquired from that exact table. No numeric guest ID is cast to a pointer.
        unsafe {
            match name {
                "eglInitialize" => {
                    if !self.ses.initialized {
                        if (api.initialize)(self.ses.d) == 0 {
                            return Err(Error::Egl(NOT_INIT));
                        }
                        self.ses.initialized = true;
                    }
                    let mut outs = Vec::with_capacity(2);
                    if k1 != 0 {
                        outs.push(Output::Int(k1, 1));
                    }
                    if k2 != 0 {
                        outs.push(Output::Int(k2, 4));
                    }
                    Self::emit(io, &outs)?;
                    Ok(1)
                }
                "eglChooseConfig" | "eglGetConfigs" => {
                    let choose = name == "eglChooseConfig";
                    let (attrs, out, cap, count) = if choose {
                        (Self::attrs(io, k1)?, k2, k3 as i32, k4)
                    } else {
                        (Vec::new(), k1, k2 as i32, k3)
                    };
                    if count == 0 || cap < 0 {
                        return Err(Error::Egl(PARAM));
                    }
                    self.load_configs(nw == 0, visual)?;
                    for &(key, val) in &attrs {
                        if !matches!(
                            key,
                            0x3020..=0x3026 | 0x3031 | 0x3032 | SURF_TYPE | RENDERABLE | 0x3042
                        ) || val < -1
                        {
                            return Err(Error::Egl(BAD_ATTR));
                        }
                    }
                    let mut matched = Vec::new();
                    for &(id, native) in &self.configs {
                        let mut accept = true;
                        for &(key, val) in &attrs {
                            if val == -1 {
                                continue;
                            }
                            let actual = self.attr(native, key)?;
                            accept &= if matches!(key, SURF_TYPE | RENDERABLE | 0x3042) {
                                actual & val == val
                            } else {
                                actual >= val
                            };
                        }
                        if accept {
                            matched.push(id);
                        }
                    }
                    let returned = if out == 0 {
                        matched.len()
                    } else {
                        matched.len().min(cap as usize)
                    };
                    let mut writes = vec![Output::Int(count, returned as i32)];
                    if out != 0 {
                        for (idx, h) in matched.into_iter().take(returned).enumerate() {
                            writes.push(Output::Handle(
                                out.checked_add(idx as u64 * 8).ok_or(Error::Memory)?,
                                h,
                            ));
                        }
                    }
                    Self::emit(io, &writes)?;
                    Ok(1)
                }
                "eglGetConfigAttrib" => {
                    let cfg = self.cfg(k1)?;
                    let val = self.attr(cfg, k2 as i32)?;
                    Self::int_output(io, k3, val)?;
                    Ok(1)
                }
                "eglCreateWindowSurface" | "eglCreatePbufferSurface" => {
                    let cfg = self.cfg(k1)?;
                    let pb = name == "eglCreatePbufferSurface";
                    let (native_window, width, height) = if pb {
                        if nw != 0 || self.control.is_none() {
                            return Err(Error::Egl(BAD_MATCH));
                        }
                        let (mut w, mut h) = (0, 0);
                        for (key, value) in Self::attrs(io, k2)? {
                            match key {
                                WIDTH => w = value,
                                HEIGHT => h = value,
                                _ => return Err(Error::Egl(BAD_ATTR)),
                            }
                        }
                        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
                            return Err(Error::Egl(PARAM));
                        }
                        (0, w as u32, h as u32)
                    } else {
                        if k2 != self.win {
                            return Err(Error::Egl(BAD_WIN));
                        }
                        if !Self::attrs(io, k3)?.is_empty() {
                            return Err(Error::Egl(BAD_ATTR));
                        }
                        (nw, w, h)
                    };
                    if self.context_config != 0 && self.context_config != k1 {
                        return Err(Error::Egl(BAD_MATCH));
                    }
                    if self.s != 0 {
                        return Err(Error::Egl(ALLOC));
                    }
                    self.ses.s = (api.surface)(self.ses.d, cfg, native_window, width, height);
                    if self.ses.s == 0 {
                        return Err(Error::Egl(ALLOC));
                    }
                    self.s = self.token()?;
                    self.surface_config = k1;
                    self.explicit_pbuffer = pb;
                    self.initialize_draw = true;
                    Ok(self.s)
                }
                "eglCreateContext" => {
                    let cfg = self.cfg(k1)?;
                    if self.surface_config != 0 && self.surface_config != k1 {
                        return Err(Error::Egl(BAD_MATCH));
                    }
                    if k2 != 0 {
                        return Err(Error::Egl(BAD_MATCH));
                    }
                    if Self::attrs(io, k3)? != [(CTX_VERSION, 2)] {
                        return Err(Error::Egl(BAD_MATCH));
                    }
                    if self.c != 0 {
                        return Err(Error::Egl(ALLOC));
                    }
                    self.ses.c = (api.context)(self.ses.d, cfg);
                    if self.ses.c == 0 {
                        return Err(Error::Egl(ALLOC));
                    }
                    self.c = self.token()?;
                    self.context_config = k1;
                    self.gl_errors = [0; 8];
                    self.initialize_draw = true;
                    Ok(self.c)
                }
                "eglMakeCurrent" => {
                    if (k1, k2, k3) == (0, 0, 0) {
                        if (api.bind)(self.ses.d, 0, 0) == 0 {
                            return Err(Error::Egl(ACCESS));
                        }
                        self.ses.bound = false;
                        return Ok(1);
                    }
                    self.surf(k1)?;
                    self.surf(k2)?;
                    self.ctx(k3)?;
                    if (api.bind_gles)() == 0 || (api.bind)(self.ses.d, self.ses.s, self.ses.c) == 0
                    {
                        return Err(Error::Egl(ACCESS));
                    }
                    self.ses.bound = true;
                    if self.initialize_draw {
                        if (api.configure_draw)(self.ses.d, self.ses.s, u32::from(nw != 0)) == 0 {
                            if (api.bind)(self.ses.d, 0, 0) != 0 {
                                self.ses.bound = false;
                            }
                            return Err(Error::Egl(BAD_SURF));
                        }
                        self.initialize_draw = false;
                    }
                    Ok(1)
                }
                "eglQuerySurface" => {
                    self.surf(k1)?;
                    let n = self.extent(k2 as i32)?;
                    Self::int_output(io, k3, n)?;
                    Ok(1)
                }
                "eglQueryContext" => {
                    self.ctx(k1)?;
                    let control = self.control.ok_or(Error::Unsupported)?;
                    if !matches!(k2 as i32, 0x3028 | 0x3086 | 0x3097 | CTX_VERSION) {
                        return Err(Error::Egl(BAD_ATTR));
                    }
                    let mut val = 0;
                    if (control.context)(self.ses.d, self.ses.c, k2 as i32, &mut val) == 0 {
                        return Err(Error::Egl(BAD_ATTR));
                    }
                    if k2 as i32 == CTX_VERSION {
                        val = 2;
                    }
                    Self::int_output(io, k3, val)?;
                    Ok(1)
                }
                "eglSwapInterval" => {
                    if !self.ses.bound {
                        return Err(Error::Egl(BAD_CTX));
                    }
                    let cfg = self.cfg(self.surface_config)?;
                    let val = k1 as i32;
                    if val < self.attr(cfg, 0x303b)? || val > self.attr(cfg, 0x303c)? {
                        return Err(Error::Egl(PARAM));
                    }
                    let control = self.control.ok_or(Error::Unsupported)?;
                    if (control.swap_interval)(self.ses.d, val) == 0 {
                        return Err(Error::Egl(ACCESS));
                    }
                    Ok(1)
                }
                "eglSwapBuffers" => {
                    self.surf(k1)?;
                    if !self.ses.bound {
                        return Err(Error::Egl(BAD_CTX));
                    }
                    let mut view = self.ses.current().map_err(Error::Backend)?;
                    if self.explicit_pbuffer {
                        // Guest-created offscreen pbuffer must not count as a
                        // presented window frame or write into a visible sink.
                        crate::Surface::swap(&mut view).map_err(Error::Backend)?;
                        return Ok(1);
                    }
                    let (bound, _, _) = self.objects.target();
                    if bound != 0 {
                        crate::gles::switch_framebuffer(self.gl, &view, bound, 0)
                            .map_err(Error::Backend)?;
                    }
                    let presented = self.presenter.present(&mut view, path, target, true, false);
                    if bound != 0 {
                        crate::gles::switch_framebuffer(self.gl, &view, 0, bound)
                            .map_err(Error::Backend)?;
                    }
                    self.last_probe = presented.map_err(|e| {
                        if e == GfxError::MultisampleReadback {
                            Error::Egl(BAD_MATCH)
                        } else {
                            Error::Backend(e)
                        }
                    })?;
                    Ok(1)
                }
                "eglDestroyContext" => {
                    self.ctx(k1)?;
                    if self.ses.bound {
                        return Err(Error::Egl(ACCESS));
                    }
                    if (api.destroy_context)(self.ses.d, self.ses.c) == 0 {
                        return Err(Error::Egl(BAD_CTX));
                    }
                    self.ses.c = 0;
                    self.c = 0;
                    self.context_config = 0;
                    self.objects = Objects::default();
                    Ok(1)
                }
                "eglDestroySurface" => {
                    self.surf(k1)?;
                    if self.ses.bound {
                        return Err(Error::Egl(ACCESS));
                    }
                    if (api.destroy_surface)(self.ses.d, self.ses.s) == 0 {
                        return Err(Error::Egl(BAD_SURF));
                    }
                    self.ses.s = 0;
                    self.s = 0;
                    self.surface_config = 0;
                    self.explicit_pbuffer = false;
                    Ok(1)
                }
                "eglTerminate" => {
                    let d = self.ses.d;
                    self.ses.release().map_err(Error::Setup)?;
                    // EGLDisplay can be initialized again. Other guest names
                    // from the previous generation must never resolve.
                    self.ses.d = d;
                    self.c = 0;
                    self.objects = Objects::default();
                    self.s = 0;
                    self.configs.clear();
                    self.surface_config = 0;
                    self.context_config = 0;
                    self.explicit_pbuffer = false;
                    self.gl_errors = [0; 8];
                    self.last_probe = None;
                    self.initialize_draw = false;
                    Ok(1)
                }
                _ => Err(Error::Unsupported),
            }
        }
    }
    /// # Safety
    /// `api` must come from the native adapter linked to this exclusive context.
    /// All pointers passed by the guest are resolved through ObjectIo.
    pub unsafe fn dispatch_draw(
        &mut self,
        api: &DrawApi,
        name: &str,
        gp: [u64; 8],
        sp: u64,
        io: &mut impl ObjectIo,
    ) -> Result<u32, Error> {
        if matches!(
            name,
            "glUniform1f" | "glUniform2f" | "glUniform3f" | "glUniform4f"
        ) {
            return Err(Error::Unsupported);
        }
        // SAFETY: GP-only commands do not consult the FP bank; same ABI as this wrapper.
        unsafe { self.dispatch_draw_regs(api, name, DrawRegisters { gp, fp: [0; 4], sp }, io) }
    }
    /// # Safety
    /// Same private context and native table contract as `dispatch_draw`.
    /// FP entries hold the raw low 32 bits of S0..S3.
    pub unsafe fn dispatch_draw_regs(
        &mut self,
        api: &DrawApi,
        name: &str,
        regs: DrawRegisters,
        io: &mut impl ObjectIo,
    ) -> Result<u32, Error> {
        let DrawRegisters { gp, fp, sp } = regs;
        let surface = self.ses.current().map_err(Error::Backend)?;
        let mut x = [0; 9];
        x[..8].copy_from_slice(&gp);
        if matches!(
            name,
            "glUniform1f" | "glUniform2f" | "glUniform3f" | "glUniform4f"
        ) {
            // GL location is W0, floats are S0..S3, *not* W1..W4.
            for (i, bits) in fp.into_iter().enumerate() {
                x[i + 1] = u64::from(bits);
            }
        }
        if matches!(
            name,
            "glVertexAttrib1f" | "glVertexAttrib2f" | "glVertexAttrib3f" | "glVertexAttrib4f"
        ) {
            for (i, bits) in fp.into_iter().enumerate() {
                x[i + 1] = u64::from(bits);
            }
        }
        if name == "glTexParameterf" {
            x[2] = u64::from(fp[0]);
        }
        // These are nine integer/pointer arguments: the ninth is at guest SP, never X8.
        if matches!(name, "glTexImage2D" | "glTexSubImage2D") {
            let mut bytes = [0; 8];
            if sp == 0 || !io.read(sp, &mut bytes) {
                return Err(Error::Memory);
            }
            x[8] = u64::from_le_bytes(bytes);
        }
        let result = self.objects.call(api, &surface, name, x, io);
        self.finish_graphics(result)
    }
    /// # Safety
    /// Use a trusted read-only query ABI from the adapter owning this context.
    pub unsafe fn dispatch_info(
        &mut self,
        api: &crate::info::InfoApi,
        name: &str,
        x: [u64; 4],
        io: &mut impl ObjectIo,
    ) -> Result<(), Error> {
        let mut args = [0; 8];
        args[..4].copy_from_slice(&x);
        // SAFETY: same caller contract as the full register variant.
        unsafe { self.dispatch_info_regs(api, name, args, io) }
    }
    /// # Safety
    /// Same private API-table contract as dispatch_info. All eight GP words
    /// are available for reflection queries with seven arguments.
    pub unsafe fn dispatch_info_regs(
        &mut self,
        api: &crate::info::InfoApi,
        name: &str,
        x: [u64; 8],
        io: &mut impl ObjectIo,
    ) -> Result<(), Error> {
        let s = self.ses.current().map_err(Error::Backend)?;
        let result = crate::info::query(api, &s, &self.objects, name, x, io);
        self.finish_graphics(result)
    }
    /// # Safety
    /// Use a trusted query ABI from the adapter owning this context.
    pub unsafe fn get_string(
        &mut self,
        api: &crate::info::InfoApi,
        key: u32,
        io: &mut impl crate::strings::StringIo,
    ) -> Result<u64, Error> {
        let s = self.ses.current().map_err(Error::Backend)?;
        let result = self.strings.query(api, &s, key, io);
        self.finish_graphics(result)
    }
    // Normalize Android-visible errors from every object/query family before
    // crossing the native boundary again. Host memory/backend failures are not
    // turned into a successful GL return.
    fn finish_graphics<T: Default>(&mut self, r: Result<T, DrawError>) -> Result<T, Error> {
        match r {
            Ok(v) => Ok(v),
            Err(DrawError::Memory) => Err(Error::Memory),
            Err(DrawError::Unsupported) => Err(Error::Unsupported),
            Err(DrawError::Backend(e)) => Err(Error::Backend(e)),
            Err(DrawError::Guest(code)) => {
                if !self.gl_errors.contains(&code) {
                    *self
                        .gl_errors
                        .iter_mut()
                        .find(|v| **v == 0)
                        .ok_or(Error::Backend(GfxError::DriverGl))? = code;
                }
                Ok(T::default())
            }
        }
    }
    /// # Safety
    /// `api` must belong to this session's authenticated native adapter.
    pub unsafe fn read_pixels(
        &mut self,
        api: &crate::pixels::PixelApi,
        x: [u64; 7],
        io: &mut impl ObjectIo,
    ) -> Result<(), Error> {
        let s = self.ses.current().map_err(Error::Backend)?;
        let result = crate::pixels::read(api, &s, x, self.objects.target(), io);
        self.finish_graphics(result)
    }
    pub fn get_egl_string(
        &mut self,
        d: u64,
        key: u32,
        io: &mut impl crate::strings::StringIo,
    ) -> Result<u64, Error> {
        if let Err(Error::Egl(code)) = self.display(d, true) {
            self.last = code;
            return Ok(0);
        }
        let slot = match key {
            0x3053 => 0,
            0x3054 => 1,
            0x3055 => 2,
            0x308d => 3,
            _ => {
                self.last = PARAM;
                return Ok(0);
            }
        };
        if let Some((pin, bytes)) = &self.egl_strings[slot] {
            return if io.unchanged(*pin, bytes) {
                Ok(pin.address)
            } else {
                Err(Error::Memory)
            };
        }
        let bytes = match slot {
            0 => {
                let api = self.control.ok_or(Error::Unsupported)?;
                let mut buf = [0u8; 1024];
                let mut n = 0;
                // SAFETY: authenticated control table, live owned display and bounded native output.
                if unsafe { (api.vendor)(self.ses.d, buf.as_mut_ptr(), buf.len(), &mut n) } == 0 {
                    self.last = PARAM;
                    return Ok(0);
                }
                let n = n as usize;
                if n < 2 || n > buf.len() || buf[n - 1] != 0 || buf[..n - 1].contains(&0) {
                    return Err(Error::Setup(InitError::Abi));
                }
                buf[..n].to_vec()
            }
            1 => b"1.4 ARMR (scoped)\0".to_vec(),
            2 => vec![0],
            _ => b"OpenGL_ES\0".to_vec(),
        };
        let pin = io.insert(slot + 5, &bytes).ok_or(Error::Memory)?;
        if pin.address == 0 || !io.unchanged(pin, &bytes) {
            return Err(Error::Memory);
        }
        self.egl_strings[slot] = Some((pin, bytes));
        Ok(pin.address)
    }
    pub fn dispatch_gl(&mut self, name: &str, x: [u64; 4], v: [u64; 4]) -> Result<u32, Error> {
        let surface = self.ses.current().map_err(Error::Backend)?;
        // SAFETY: retained table belongs to the session, per checked constructor.
        let mut gl = unsafe { ScalarGles::new(self.gl, surface) }.map_err(map_gl)?;
        gl.errors = self.gl_errors;
        let r = gl.dispatch(name, x, v);
        self.gl_errors = gl.errors;
        r.map_err(map_gl)
    }
}
fn map_gl(e: GlDispatch) -> Error {
    match e {
        GlDispatch::Unsupported => Error::Unsupported,
        GlDispatch::Backend(g) => Error::Backend(g),
    }
}
