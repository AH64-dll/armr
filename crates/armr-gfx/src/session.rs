//! First-party ownership of a dedicated EGL session in a per-app worker.
//! Rust drives acquisition, failure rollback and teardown; C only calls EGL/GLES.
use super::{AngleApi, CurrentSurface, GfxError};
use std::{marker::PhantomData, num::NonZeroUsize, rc::Rc};

#[repr(C)]
pub struct SessionApi {
    pub version: u32,
    pub size: u32,
    pub thread_idle: unsafe extern "C" fn() -> i32,
    pub display: unsafe extern "C" fn(u32, usize) -> usize,
    pub initialize: unsafe extern "C" fn(usize) -> i32,
    pub bind_gles: unsafe extern "C" fn() -> i32,
    pub config: unsafe extern "C" fn(usize, u32, u32) -> usize,
    pub surface: unsafe extern "C" fn(usize, usize, usize, u32, u32) -> usize,
    pub context: unsafe extern "C" fn(usize, usize) -> usize,
    pub bind: unsafe extern "C" fn(usize, usize, usize) -> i32,
    pub configure_draw: unsafe extern "C" fn(usize, usize, u32) -> i32,
    pub destroy_context: unsafe extern "C" fn(usize, usize) -> i32,
    pub destroy_surface: unsafe extern "C" fn(usize, usize) -> i32,
    pub terminate: unsafe extern "C" fn(usize) -> i32,
}
#[derive(Clone, Copy, Debug)]
pub enum Target {
    /// Explicit headless test surface on Mesa. Never reported as a visible GPU.
    MesaPbuffer { width: u32, height: u32 },
    X11Window {
        display: NonZeroUsize,
        window: NonZeroUsize,
        visual_id: u32,
    },
    /// The window is a wl_egl_window*, not a wl_surface*.
    WaylandWindow {
        display: NonZeroUsize,
        window: NonZeroUsize,
    },
    /// Hardware ANGLE D3D11 only. The EGL render target may be the hidden
    /// fixed-size child; ARMR's GDI presenter targets the visible display child.
    D3d11Window {
        device_context: NonZeroUsize,
        window: NonZeroUsize,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitError {
    Abi,
    InvalidDimensions,
    InvalidVisual,
    ThreadBusy,
    Display,
    Initialize,
    BindApi,
    Config,
    Surface,
    Context,
    MakeCurrent,
    Configure,
    Teardown,
}
pub struct Session<'a> {
    pub(crate) api: &'a SessionApi,
    pub(crate) gfx: &'a AngleApi,
    pub(crate) d: usize,
    pub(crate) s: usize,
    pub(crate) c: usize,
    pub(crate) initialized: bool,
    pub(crate) bound: bool,
    _owner: PhantomData<Rc<()>>,
}
impl Target {
    pub(crate) fn parts(self) -> Result<(u32, usize, usize, u32, u32, u32), InitError> {
        Ok(match self {
            Target::MesaPbuffer { width, height }
                if (1..=4096).contains(&width) && (1..=4096).contains(&height) =>
            {
                (0, 0, 0, 0, width, height)
            }
            Target::MesaPbuffer { .. } => return Err(InitError::InvalidDimensions),
            Target::X11Window {
                display,
                window,
                visual_id,
            } if visual_id != 0 => (1, display.get(), window.get(), visual_id, 0, 0),
            Target::X11Window { .. } => return Err(InitError::InvalidVisual),
            Target::WaylandWindow { display, window } => (2, display.get(), window.get(), 0, 0, 0),
            Target::D3d11Window {
                device_context,
                window,
            } => (3, device_context.get(), window.get(), 0, 0, 0),
        })
    }
}
impl<'a> Session<'a> {
    pub(crate) fn empty(api: &'a SessionApi, gfx: &'a AngleApi) -> Self {
        Self {
            api,
            gfx,
            d: 0,
            s: 0,
            c: 0,
            initialized: false,
            bound: false,
            _owner: PhantomData,
        }
    }
    /// Open on a dedicated worker/owner thread. Any partially acquired resources
    /// are unwound on failure; a cleanup failure is reported as Teardown.
    ///
    /// # Safety
    /// Both tables must come from the same trusted, linked adapter and stay
    /// loaded. All native display/window handles must be valid for the *named*
    /// platform and outlive this session (the caller owns their lifecycle).
    /// The worker must exclusively own this EGLDisplay and keep current binding
    /// on this thread: eglTerminate would invalidate other users of that display.
    pub unsafe fn open(
        api: &'a SessionApi,
        gfx: &'a AngleApi,
        target: Target,
    ) -> Result<Self, InitError> {
        if api.version != 1
            || api.size as usize != std::mem::size_of::<SessionApi>()
            || gfx.version != 1
            || gfx.size as usize != std::mem::size_of::<AngleApi>()
        {
            return Err(InitError::Abi);
        }
        let (k, nd, nw, visual, w, h) = target.parts()?;
        // SAFETY: caller owns a dedicated worker. Each subsequent call receives
        // handles previously created here; rollback handles only completed steps.
        let mut session = Self::empty(api, gfx);
        let attempt = (|| unsafe {
            if (api.thread_idle)() == 0 {
                return Err(InitError::ThreadBusy);
            }
            session.d = (api.display)(k, nd);
            if session.d == 0 {
                return Err(InitError::Display);
            }
            if (api.initialize)(session.d) == 0 {
                return Err(InitError::Initialize);
            }
            session.initialized = true;
            if (api.bind_gles)() == 0 {
                return Err(InitError::BindApi);
            }
            let cfg = (api.config)(session.d, u32::from(nw == 0), visual);
            if cfg == 0 {
                return Err(InitError::Config);
            }
            session.s = (api.surface)(session.d, cfg, nw, w, h);
            if session.s == 0 {
                return Err(InitError::Surface);
            }
            session.c = (api.context)(session.d, cfg);
            if session.c == 0 {
                return Err(InitError::Context);
            }
            if (api.bind)(session.d, session.s, session.c) == 0 {
                return Err(InitError::MakeCurrent);
            }
            session.bound = true;
            if (api.configure_draw)(session.d, session.s, u32::from(nw != 0)) == 0 {
                return Err(InitError::Configure);
            }
            Ok(())
        })();
        match attempt {
            Ok(()) => Ok(session),
            Err(e) => {
                session.release()?;
                Err(e)
            }
        }
    }
    pub fn current(&mut self) -> Result<CurrentSurface<'_>, GfxError> {
        // SAFETY: the owned session keeps the current native objects alive for
        // this exclusive borrow. C checks current identity at every operation.
        if !self.bound {
            return Err(GfxError::NotCurrent);
        }
        let view = unsafe { CurrentSurface::capture(self.gfx) }?;
        if (view.view.display, view.view.surface, view.view.context) != (self.d, self.s, self.c) {
            return Err(GfxError::NotCurrent);
        }
        Ok(view)
    }
    pub fn close(mut self) -> Result<(), InitError> {
        self.release()
    }
    pub(crate) fn release(&mut self) -> Result<(), InitError> {
        let mut ok = true;
        // SAFETY: session is owner-thread-only. Unbind before destroying objects,
        // then terminate its exclusively owned display. Try every release even
        // when an earlier one fails. Clear state to avoid duplicate destruction.
        unsafe {
            if self.bound {
                ok &= (self.api.bind)(self.d, 0, 0) != 0;
                self.bound = false;
            }
            if self.c != 0 {
                ok &= (self.api.destroy_context)(self.d, self.c) != 0;
                self.c = 0;
            }
            if self.s != 0 {
                ok &= (self.api.destroy_surface)(self.d, self.s) != 0;
                self.s = 0;
            }
            if self.initialized {
                ok &= (self.api.terminate)(self.d) != 0;
                self.initialized = false;
            }
        }
        self.d = 0;
        if ok {
            Ok(())
        } else {
            Err(InitError::Teardown)
        }
    }
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
