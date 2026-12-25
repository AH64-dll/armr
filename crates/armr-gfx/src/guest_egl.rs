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
    "ANativeWindow_setBuffersGeometry",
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
    d: u64,
    cfg: u64,
    s: u64,
    c: u64,
    native_cfg: usize,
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
            d: 0,
            cfg: 0,
            s: 0,
            c: 0,
            native_cfg: 0,
            last: OK,
            objects: Objects::default(),
            strings: crate::strings::Cache::default(),
            gl_errors: [0; 8],
            initialize_draw: false,
            presenter: Presenter::default(),
            last_probe: None,
        })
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
    fn cfg(&self, h: u64) -> Result<(), Error> {
        if self.cfg != 0 && self.cfg == h {
            Ok(())
        } else {
            Err(Error::Egl(BAD_CFG))
        }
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
    fn attr(&self, key: i32) -> Result<i32, Error> {
        // Android window HAL format, not an X11 visual ID. This adapter selects
        // normalized RGBA8 windows; the native platform visual stays private.
        if key == VISUAL {
            return Ok(1);
        }
        // An explicitly headless worker uses a pbuffer as the backing for
        // its guest window. Expose only the supported guest window route.
        if key == SURF_TYPE {
            return Ok(4);
        }
        let mut v = 0;
        // SAFETY: only reached after initialisation/config selection; valid output slot.
        if unsafe { (self.query.attribute)(self.ses.d, self.native_cfg, key, &mut v) } == 0 {
            return Err(Error::Egl(BAD_ATTR));
        }
        Ok(if key == RENDERABLE { v & 4 } else { v })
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
                    || self.s != 0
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
                    _ if self.s == 0 => (-95i32) as u32 as u64,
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
                "eglChooseConfig" => {
                    let attributes = Self::attrs(io, k1)?;
                    if k4 == 0 || (k3 as i32) < 0 {
                        return Err(Error::Egl(PARAM));
                    }
                    if self.native_cfg == 0 {
                        self.native_cfg = (api.config)(self.ses.d, u32::from(nw == 0), visual);
                        if self.native_cfg == 0 {
                            return Err(Error::Egl(BAD_CFG));
                        }
                        self.cfg = self.token()?;
                    }
                    let mut matches = true;
                    for (key, val) in attributes {
                        if !matches!(key, 0x3021..=0x3026 | SURF_TYPE | RENDERABLE) {
                            return Err(Error::Egl(BAD_ATTR));
                        }
                        if val == -1 {
                            continue;
                        }
                        if val < 0 {
                            return Err(Error::Egl(BAD_ATTR));
                        }
                        let available = self.attr(key)?;
                        matches &= if matches!(key, SURF_TYPE | RENDERABLE) {
                            available & val == val
                        } else {
                            available >= val
                        };
                    }
                    let n = if matches && (k2 == 0 || k3 as i32 != 0) {
                        1
                    } else {
                        0
                    };
                    let mut outs = vec![Output::Int(k4, n)];
                    if n == 1 && k2 != 0 {
                        outs.push(Output::Handle(k2, self.cfg));
                    }
                    Self::emit(io, &outs)?;
                    Ok(1)
                }
                "eglGetConfigAttrib" => {
                    self.cfg(k1)?;
                    let val = self.attr(k2 as i32)?;
                    Self::int_output(io, k3, val)?;
                    Ok(1)
                }
                "eglCreateWindowSurface" => {
                    self.cfg(k1)?;
                    if k2 != self.win {
                        return Err(Error::Egl(BAD_WIN));
                    }
                    if !Self::attrs(io, k3)?.is_empty() {
                        return Err(Error::Egl(BAD_ATTR));
                    }
                    if self.s != 0 {
                        return Err(Error::Egl(ALLOC));
                    }
                    self.ses.s = (api.surface)(self.ses.d, self.native_cfg, nw, w, h);
                    if self.ses.s == 0 {
                        return Err(Error::Egl(ALLOC));
                    }
                    self.s = self.token()?;
                    self.initialize_draw = true;
                    Ok(self.s)
                }
                "eglCreateContext" => {
                    self.cfg(k1)?;
                    if k2 != 0 {
                        return Err(Error::Egl(BAD_MATCH));
                    }
                    if Self::attrs(io, k3)? != [(CTX_VERSION, 2)] {
                        return Err(Error::Egl(BAD_MATCH));
                    }
                    if self.c != 0 {
                        return Err(Error::Egl(ALLOC));
                    }
                    self.ses.c = (api.context)(self.ses.d, self.native_cfg);
                    if self.ses.c == 0 {
                        return Err(Error::Egl(ALLOC));
                    }
                    self.c = self.token()?;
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
                    if (api.bind)(self.ses.d, self.ses.s, self.ses.c) == 0 {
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
                "eglSwapBuffers" => {
                    self.surf(k1)?;
                    if !self.ses.bound {
                        return Err(Error::Egl(BAD_CTX));
                    }
                    let mut view = self.ses.current().map_err(Error::Backend)?;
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
                    self.last_probe = presented.map_err(Error::Backend)?;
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
                    self.cfg = 0;
                    self.native_cfg = 0;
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
