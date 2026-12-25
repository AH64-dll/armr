//! Optional ANGLE/EGL adapter for the shared native activity driver. The host
//! supplies the target and chooses direct presentation or a readback consumer.
use armr_cpu::owned::Registers;
use armr_gfx::draw::{DrawApi, ObjectIo, IMPORTS as DRAW};
use armr_gfx::gles::{ScalarApi, IMPORTS as GL};
use armr_gfx::guest_egl::{Error, GuestEgl, GuestIo, Output, QueryApi, IMPORTS as EGL};
use armr_gfx::session::{SessionApi, Target};
use armr_gfx::{AngleApi, Blit, PresentPath};
use armr_memory::AddressSpace;
use armr_native_activity::{Fault, Media};
use std::sync::OnceLock;
extern "C" {
    fn armr_angle_get_api_v1() -> *const AngleApi;
    fn armr_egl_get_session_api_v1() -> *const SessionApi;
    fn armr_egl_get_query_api_v1() -> *const QueryApi;
    fn armr_gl_get_draw_api_v1() -> *const DrawApi;
    fn armr_gl_get_scalar_api_v1() -> *const ScalarApi;
}
struct Io<'a>(&'a mut AddressSpace);
impl ObjectIo for Io<'_> {
    fn read(&self, p: u64, b: &mut [u8]) -> bool {
        self.0.read(p, b).is_ok()
    }
    fn writable(&self, p: u64, n: usize) -> bool {
        self.0.check_write(p, n).is_ok()
    }
    fn write(&mut self, p: u64, b: &[u8]) -> bool {
        self.0.write(p, b).is_ok()
    }
}
impl GuestIo for Io<'_> {
    fn int(&self, addr: u64) -> Option<i32> {
        let mut b = [0; 4];
        self.0.read(addr, &mut b).ok()?;
        Some(i32::from_le_bytes(b))
    }
    fn outputs(&mut self, writes: &[Output]) -> bool {
        if !writes.iter().all(|w| match w {
            Output::Int(p, _) => self.0.check_write(*p, 4).is_ok(),
            Output::Handle(p, _) => self.0.check_write(*p, 8).is_ok(),
        }) {
            return false;
        }
        writes.iter().all(|w| match w {
            Output::Int(p, n) => self.0.write(*p, &n.to_le_bytes()).is_ok(),
            Output::Handle(p, n) => self.0.write(*p, &n.to_le_bytes()).is_ok(),
        })
    }
}
pub struct NativeGles<B> {
    draw: &'static DrawApi,
    guest: GuestEgl<'static>,
    path: PresentPath,
    sink: Option<B>,
}
impl<B: Blit> NativeGles<B> {
    /// # Safety
    /// The linked C adapter must provide the matching immutable tables. A
    /// native target's display/window must be valid, private to this session,
    /// and owned on this thread until drop. Pbuffer does not require a window.
    pub unsafe fn open(
        target: Target,
        window: u64,
        path: PresentPath,
        sink: Option<B>,
    ) -> Result<Self, Error> {
        // SAFETY: pointers to immutable static data, from the same native adapter.
        let (Some(s), Some(a), Some(q), Some(g)) = (
            unsafe { armr_egl_get_session_api_v1().as_ref() },
            unsafe { armr_angle_get_api_v1().as_ref() },
            unsafe { armr_egl_get_query_api_v1().as_ref() },
            unsafe { armr_gl_get_scalar_api_v1().as_ref() },
        ) else {
            return Err(Error::Setup(armr_gfx::session::InitError::Abi));
        };
        // SAFETY: caller provides the appropriate native target lifetime/thread.
        Ok(Self {
            draw: unsafe { armr_gl_get_draw_api_v1().as_ref() }
                .ok_or(Error::Setup(armr_gfx::session::InitError::Abi))?,
            guest: unsafe { GuestEgl::new(s, a, q, g, target, window)? },
            path,
            sink,
        })
    }
    pub fn sink(&self) -> Option<&B> {
        self.sink.as_ref()
    }
    pub fn swaps(&self) -> u64 {
        self.guest.successful_swaps()
    }
}
impl<B: Blit> Media for NativeGles<B> {
    fn imports(&self) -> &'static [&'static str] {
        static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
        NAMES
            .get_or_init(|| GL.iter().chain(DRAW).chain(EGL).copied().collect())
            .as_slice()
    }
    fn call(&mut self, name: &str, r: &mut Registers, mem: &mut AddressSpace) -> Result<(), Fault> {
        if GL.contains(&name) {
            // Only glGetError returns a result. Void GL commands leave x0 alone.
            let result = self
                .guest
                .dispatch_gl(
                    name,
                    r.x[..4].try_into().unwrap(),
                    [r.v[0][0], r.v[1][0], r.v[2][0], r.v[3][0]],
                )
                .map_err(|_| Fault::Service("AArch64 GLES command/host context"))?;
            if name == "glGetError" {
                r.x[0] = u64::from(result);
            }
        } else if DRAW.contains(&name) {
            // SAFETY: draw table is from this exact linked adapter, per constructor.
            let result = unsafe {
                self.guest.dispatch_draw(
                    self.draw,
                    name,
                    r.x[..8].try_into().unwrap(),
                    r.sp,
                    &mut Io(mem),
                )
            }
            .map_err(|_| Fault::Service("AArch64 GLES draw or guest memory"))?;
            if matches!(
                name,
                "glCreateShader"
                    | "glCreateProgram"
                    | "glGetUniformLocation"
                    | "glGetAttribLocation"
            ) {
                r.x[0] = u64::from(result);
            }
        } else {
            r.x[0] = self
                .guest
                .dispatch(
                    name,
                    r.x[..5].try_into().unwrap(),
                    &mut Io(mem),
                    self.path,
                    self.sink.as_mut().map(|b| b as &mut dyn Blit),
                )
                .map_err(|_| Fault::Service("Android window/EGL import or guest output"))?;
        }
        Ok(())
    }
}
