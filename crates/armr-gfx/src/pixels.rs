//! Explicit, bounds-checked RGBA8 subrectangle readback. The private
//! host staging is tight; guest row padding is never overwritten.
use crate::{
    draw::{DrawError, ObjectIo, R},
    status, CurrentSurface, CurrentView, GfxError, MAX_READBACK,
};
pub const IMPORTS: &[&str] = &["glReadPixels"];
#[repr(C)]
pub struct PixelApi {
    pub version: u32,
    pub size: u32,
    pub layout: unsafe extern "C" fn(*const CurrentView, *const u32, *mut u32) -> i32,
    pub copy: unsafe extern "C" fn(*const CurrentView, *const u32, *mut u8, usize) -> i32,
}
pub(crate) fn read(
    api: &PixelApi,
    s: &CurrentSurface<'_>,
    x: [u64; 7],
    target: (u32, u32, u32),
    io: &mut impl ObjectIo,
) -> R<()> {
    if !matches!(api.version, 1 | 2) || api.size as usize != std::mem::size_of::<PixelApi>() {
        return Err(DrawError::Backend(GfxError::Abi));
    }
    if x[4] as u32 != 0x1908 || x[5] as u32 != 0x1401 {
        return Err(DrawError::Guest(crate::draw::ENUM));
    }
    if api.version == 1 && target.0 != 0 {
        return Err(DrawError::Unsupported);
    }
    let mut rect = [0u32; 7];
    rect[4..].copy_from_slice(&[target.0, target.1, target.2]);
    for (i, v) in rect[..4].iter_mut().enumerate() {
        let n = x[i] as u32;
        if (n as i32) < 0 {
            return Err(DrawError::Guest(crate::draw::VALUE));
        }
        *v = n;
    }
    let mut align = 0;
    // SAFETY: only checked coords and one out integer to linked adapter. It rejects foreign framebuffer/PBO/skip state.
    let described = status(unsafe { (api.layout)(&s.view, rect.as_ptr(), &mut align) });
    if described == Err(GfxError::Bound) {
        return Err(DrawError::Guest(crate::draw::VALUE));
    }
    if described == Err(GfxError::FramebufferIncomplete) {
        return Err(DrawError::Guest(0x0506));
    }
    if described == Err(GfxError::MultisampleReadback) {
        return Err(DrawError::Guest(crate::draw::OP));
    }
    described.map_err(DrawError::Backend)?;
    if !matches!(align, 1 | 2 | 4 | 8) {
        return Err(DrawError::Backend(GfxError::Abi));
    }
    let (w, h) = (rect[2] as usize, rect[3] as usize);
    let row = w
        .checked_mul(4)
        .ok_or(DrawError::Guest(crate::draw::VALUE))?;
    let size = row
        .checked_mul(h)
        .filter(|n| *n <= MAX_READBACK)
        .ok_or(DrawError::Guest(crate::draw::VALUE))?;
    if size == 0 {
        return Ok(());
    }
    let stride = row.next_multiple_of(align as usize);
    let ptr = x[6];
    let span = (h - 1)
        .checked_mul(stride)
        .and_then(|n| n.checked_add(row))
        .ok_or(DrawError::Memory)?;
    if ptr == 0 || ptr.checked_add(span as u64 - 1).is_none() || !io.writable(ptr, span) {
        return Err(DrawError::Memory);
    }
    let mut bytes = vec![0; size];
    status(unsafe { (api.copy)(&s.view, rect.as_ptr(), bytes.as_mut_ptr(), bytes.len()) })
        .map_err(DrawError::Backend)?;
    if stride == row {
        if !io.write(ptr, &bytes) {
            return Err(DrawError::Memory);
        }
    } else {
        for (i, src) in bytes.chunks_exact(row).enumerate() {
            if !io.write(ptr + (i * stride) as u64, src) {
                return Err(DrawError::Memory);
            }
        }
    }
    Ok(())
}
