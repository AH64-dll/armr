//! Win32 readback fallback for the visible aspect-fit child window. Does not draw
//! host-generated frames; the source must be the actual guest framebuffer.
use super::{Blit, Extent, GfxError};
use std::{
    ffi::c_void,
    marker::PhantomData,
    ptr::{null_mut, NonNull},
    rc::Rc,
};
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[repr(C)]
struct Header {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    image: u32,
    x: i32,
    y: i32,
    used: u32,
    important: u32,
}
#[repr(C)]
struct Info {
    header: Header,
    colors: [u32; 1],
}
const _: [(); 40] = [(); std::mem::size_of::<Header>()];
#[link(name = "user32")]
extern "system" {
    fn GetDCEx(hwnd: *mut c_void, region: *mut c_void, flags: u32) -> *mut c_void;
    fn ReleaseDC(hwnd: *mut c_void, dc: *mut c_void) -> i32;
    fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn SetStretchBltMode(dc: *mut c_void, mode: i32) -> i32;
    fn SetBrushOrgEx(dc: *mut c_void, x: i32, y: i32, prev: *mut c_void) -> i32;
    fn StretchDIBits(
        dc: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        bits: *const c_void,
        info: *const Info,
        usage: u32,
        rop: u32,
    ) -> i32;
}
pub struct WindowBlit<'window> {
    hwnd: NonNull<c_void>,
    _lifetime: PhantomData<&'window mut c_void>,
    _owner: PhantomData<Rc<()>>,
}
impl WindowBlit<'_> {
    /// # Safety
    /// HWND must name a live ARMR display window on this thread, and remain
    /// valid for the lifetime of the returned value. Never accept a guest HWND.
    pub unsafe fn borrow(hwnd: NonNull<c_void>) -> Self {
        Self {
            hwnd,
            _lifetime: PhantomData,
            _owner: PhantomData,
        }
    }
}
impl Blit for WindowBlit<'_> {
    fn bottom_up_bgra(&mut self, e: Extent, pixels: &[u8]) -> Result<(), GfxError> {
        if e.rgba_len()? != pixels.len() {
            return Err(GfxError::Bound);
        }
        let mut r = Rect {
            left: 0,
            right: 0,
            top: 0,
            bottom: 0,
        };
        let h = self.hwnd.as_ptr();
        // SAFETY: hwnd validity per borrow; rect is writable. Positive DIB height
        // matches GL bottom-up rows; no second vertical flip. Get a fresh DC to
        // respect sibling clipping. Release it even when the blit fails.
        unsafe {
            if GetClientRect(h, &mut r) == 0 || r.right <= r.left || r.bottom <= r.top {
                return Err(GfxError::Blit);
            }
            let dw = r.right.checked_sub(r.left).ok_or(GfxError::Bound)?;
            let dh = r.bottom.checked_sub(r.top).ok_or(GfxError::Bound)?;
            let dc = GetDCEx(h, null_mut(), 0x10);
            if dc.is_null() {
                return Err(GfxError::Blit);
            }
            let (w, ht) = (e.width as i32, e.height as i32);
            let info = Info {
                header: Header {
                    size: 40,
                    width: w,
                    height: ht,
                    planes: 1,
                    bits: 32,
                    compression: 0,
                    image: 0,
                    x: 0,
                    y: 0,
                    used: 0,
                    important: 0,
                },
                colors: [0],
            };
            let valid = SetStretchBltMode(dc, 4) != 0
                && SetBrushOrgEx(dc, 0, 0, null_mut()) != 0
                && StretchDIBits(
                    dc,
                    0,
                    0,
                    dw,
                    dh,
                    0,
                    0,
                    w,
                    ht,
                    pixels.as_ptr().cast(),
                    &info,
                    0,
                    0x00cc0020,
                ) > 0;
            let released = ReleaseDC(h, dc) != 0;
            if valid && released {
                Ok(())
            } else {
                Err(GfxError::Blit)
            }
        }
    }
}
