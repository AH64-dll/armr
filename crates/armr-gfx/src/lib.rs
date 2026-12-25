//! Host presentation boundary; no guest code or driver call in unit-test doubles.
//! Native backends borrow the active EGL context, they do not own its lifetime.
#![deny(unsafe_op_in_unsafe_fn)]
use std::{marker::PhantomData, rc::Rc};

pub mod draw;
mod framebuffer;
pub mod gles;
pub mod guest_egl;
pub mod info;
pub mod pacing;
pub mod pixels;
pub mod proc_slot;
mod renderbuffer;
pub mod session;
pub mod strings;
mod texture;

pub const MAX_READBACK: usize = 64 * 1024 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GfxError {
    BadArgument,
    NotCurrent,
    DriverEgl,
    DriverGl,
    PackState,
    Bound,
    Framebuffer,
    FramebufferIncomplete,
    MultisampleReadback,
    Abi,
    Allocation,
    Blit,
    Unknown(i32),
}
fn status(n: i32) -> Result<(), GfxError> {
    if n == 0 {
        return Ok(());
    }
    Err(match n {
        1 => GfxError::BadArgument,
        2 => GfxError::NotCurrent,
        3 => GfxError::DriverEgl,
        4 => GfxError::DriverGl,
        5 => GfxError::PackState,
        6 => GfxError::Bound,
        7 => GfxError::Framebuffer,
        8 => GfxError::FramebufferIncomplete,
        9 => GfxError::MultisampleReadback,
        v => GfxError::Unknown(v),
    })
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Extent {
    pub width: u32,
    pub height: u32,
}
impl Extent {
    pub fn rgba_len(self) -> Result<usize, GfxError> {
        let n = u64::from(self.width) * u64::from(self.height);
        if n == 0 || n > (MAX_READBACK / 4) as u64 {
            return Err(GfxError::Bound);
        }
        Ok(n as usize * 4)
    }
}
#[repr(C)]
#[derive(Default)]
pub struct CurrentView {
    display: usize,
    context: usize,
    surface: usize,
}
#[repr(C)]
pub struct AngleApi {
    pub version: u32,
    pub size: u32,
    pub capture_current: unsafe extern "C" fn(*mut CurrentView) -> i32,
    pub extent: unsafe extern "C" fn(*const CurrentView, *mut Extent) -> i32,
    pub read_rgba8: unsafe extern "C" fn(*const CurrentView, *mut u8, usize) -> i32,
    pub swap: unsafe extern "C" fn(*const CurrentView) -> i32,
}
pub trait Surface {
    fn extent(&self) -> Result<Extent, GfxError>;
    fn read_rgba(&mut self, out: &mut [u8]) -> Result<(), GfxError>;
    fn swap(&mut self) -> Result<(), GfxError>;
}
pub struct CurrentSurface<'a> {
    api: &'a AngleApi,
    view: CurrentView,
    _owner: PhantomData<Rc<()>>,
}
impl<'a> CurrentSurface<'a> {
    /// # Safety
    /// Supply the ABI table returned by the trusted, linked native adapter, with
    /// its library loaded and this EGL session alive for the entire borrow.
    /// Use only at host command boundaries with guest GL errors already saved.
    pub unsafe fn capture(api: &'a AngleApi) -> Result<Self, GfxError> {
        if api.version != 1 || api.size as usize != std::mem::size_of::<AngleApi>() {
            return Err(GfxError::Abi);
        }
        let mut view = CurrentView::default();
        // SAFETY: validated table per caller contract; ABI writes exactly one view.
        status(unsafe { (api.capture_current)(&mut view) })?;
        Ok(Self {
            api,
            view,
            _owner: PhantomData,
        })
    }
}
impl Surface for CurrentSurface<'_> {
    fn extent(&self) -> Result<Extent, GfxError> {
        let mut e = Extent::default();
        // SAFETY: owned initialized view and writable extent; C rechecks current identity.
        status(unsafe { (self.api.extent)(&self.view, &mut e) })?;
        Ok(e)
    }
    fn read_rgba(&mut self, out: &mut [u8]) -> Result<(), GfxError> {
        if self.extent()?.rgba_len()? != out.len() {
            return Err(GfxError::Bound);
        }
        // SAFETY: slice is writable for exactly len bytes; C rejects unsafe pack state
        // and independently rechecks current size before invoking the GL driver.
        status(unsafe { (self.api.read_rgba8)(&self.view, out.as_mut_ptr(), out.len()) })
    }
    fn swap(&mut self) -> Result<(), GfxError> {
        // SAFETY: view is stack-owned; same-thread context is revalidated at native call.
        status(unsafe { (self.api.swap)(&self.view) })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentPath {
    Direct,
    ReadbackBlit,
}
/// Windows starts with the legacy readback path. Do not turn direct presentation
/// on by default until it is demonstrably visible in the shell on actual hardware.
pub fn default_windows_path() -> PresentPath {
    PresentPath::ReadbackBlit
}
pub trait Blit {
    fn bottom_up_bgra(&mut self, e: Extent, pixels: &[u8]) -> Result<(), GfxError>;
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub pixels: usize,
    pub lit: usize,
    pub near_white: usize,
    pub nonzero_alpha: usize,
    pub max_rgb: u16,
}
fn scan(bytes: &[u8]) -> Probe {
    let mut p = Probe::default();
    for c in bytes.chunks_exact(4) {
        let rgb = u16::from(c[0]) + u16::from(c[1]) + u16::from(c[2]);
        p.pixels += 1;
        p.lit += usize::from(rgb > 12);
        p.nonzero_alpha += usize::from(c[3] != 0);
        p.near_white += usize::from(c[..3].iter().all(|x| *x > 240));
        p.max_rgb = p.max_rgb.max(rgb);
    }
    p
}
#[derive(Debug, Default)]
pub struct Presenter {
    successful: u64,
    scratch: Vec<u8>,
}
impl Presenter {
    pub fn successful_swaps(&self) -> u64 {
        self.successful
    }
    /// Reads framebuffer zero only. A different draw FBO still allows swap,
    /// but must never be reported as a visible guest frame. Sampling itself
    /// is not evidence of an interactive game or display visibility.
    pub fn present(
        &mut self,
        surface: &mut dyn Surface,
        mode: PresentPath,
        mut target: Option<&mut dyn Blit>,
        fb0: bool,
        force_probe: bool,
    ) -> Result<Option<Probe>, GfxError> {
        let next = self.successful.checked_add(1).ok_or(GfxError::Bound)?;
        let sample = force_probe || next <= 3 || next % 120 == 0;
        let mut result = None;
        if fb0 && (mode == PresentPath::ReadbackBlit || sample) {
            let extent = surface.extent()?;
            let len = extent.rgba_len()?;
            if mode == PresentPath::ReadbackBlit && target.is_none() {
                return Err(GfxError::Blit);
            }
            if len > self.scratch.len() {
                self.scratch
                    .try_reserve_exact(len - self.scratch.len())
                    .map_err(|_| GfxError::Allocation)?;
            }
            self.scratch.resize(len, 0);
            surface.read_rgba(&mut self.scratch)?;
            if sample {
                result = Some(scan(&self.scratch));
            }
            if mode == PresentPath::ReadbackBlit {
                for p in self.scratch.chunks_exact_mut(4) {
                    p.swap(0, 2);
                    p[3] = 255;
                }
                target
                    .take()
                    .ok_or(GfxError::Blit)?
                    .bottom_up_bgra(extent, &self.scratch)?;
            }
        }
        surface.swap()?;
        self.successful = next;
        Ok(result)
    }
}
#[cfg(windows)]
pub mod win32;
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct S {
        reads: usize,
        swaps: usize,
        fail: bool,
    }
    impl Surface for S {
        fn extent(&self) -> Result<Extent, GfxError> {
            Ok(Extent {
                width: 1,
                height: 2,
            })
        }
        fn read_rgba(&mut self, d: &mut [u8]) -> Result<(), GfxError> {
            d.copy_from_slice(&[255, 0, 0, 99, 1, 2, 3, 0]);
            self.reads += 1;
            Ok(())
        }
        fn swap(&mut self) -> Result<(), GfxError> {
            if self.fail {
                return Err(GfxError::DriverEgl);
            }
            self.swaps += 1;
            Ok(())
        }
    }
    struct B(Vec<u8>);
    impl Blit for B {
        fn bottom_up_bgra(&mut self, _: Extent, d: &[u8]) -> Result<(), GfxError> {
            self.0 = d.to_vec();
            Ok(())
        }
    }
    #[test]
    fn read_once_rgba_probe_before_gdi_swizzle() {
        let mut s = S::default();
        let mut b = B(Vec::new());
        let mut p = Presenter::default();
        let r = p
            .present(&mut s, default_windows_path(), Some(&mut b), true, false)
            .unwrap()
            .unwrap();
        assert_eq!(
            (r.lit, r.pixels, r.nonzero_alpha, r.max_rgb),
            (1, 2, 1, 255)
        );
        assert_eq!(b.0, [0, 0, 255, 255, 3, 2, 1, 255]);
        assert_eq!((s.reads, s.swaps), (1, 1));
    }
    #[test]
    fn direct_uses_probe_schedule_not_every_frame() {
        let mut s = S::default();
        let mut p = Presenter::default();
        for _ in 0..120 {
            p.present(&mut s, PresentPath::Direct, None, true, false)
                .unwrap();
        }
        assert_eq!((s.reads, s.swaps), (4, 120));
        p.present(&mut s, PresentPath::Direct, None, false, true)
            .unwrap();
        assert_eq!(s.reads, 4);
    }
    #[test]
    fn failure_is_not_success() {
        let mut s = S {
            fail: true,
            ..S::default()
        };
        let mut p = Presenter::default();
        assert_eq!(
            p.present(&mut s, PresentPath::ReadbackBlit, None, true, false),
            Err(GfxError::Blit)
        );
        assert_eq!(s.reads, 0);
        assert_eq!(
            p.present(&mut s, PresentPath::Direct, None, true, false),
            Err(GfxError::DriverEgl)
        );
        assert_eq!(p.successful_swaps(), 0);
        assert_eq!(
            Extent {
                width: u32::MAX,
                height: u32::MAX
            }
            .rgba_len(),
            Err(GfxError::Bound)
        );
    }
}
