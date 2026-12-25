//! Pointer-safe driver state and compiler diagnostics. Object bindings and
//! admitted caps must describe the guest namespace, not the driver's real names.
use crate::{
    draw::{DrawError, ObjectIo, Objects, R},
    status, CurrentSurface, CurrentView,
};
pub const IMPORTS: &[&str] = &[
    "glGetIntegerv",
    "glGetFloatv",
    "glGetBooleanv",
    "glGetShaderInfoLog",
    "glGetProgramInfoLog",
];
#[repr(C)]
pub struct InfoApi {
    pub version: u32,
    pub size: u32,
    pub read: unsafe extern "C" fn(
        *const CurrentView,
        u32,
        u32,
        u32,
        *mut u8,
        usize,
        *mut u32,
        *mut u32,
    ) -> i32,
}
pub(crate) fn call(
    api: &InfoApi,
    s: &CurrentSurface<'_>,
    op: u32,
    key: u32,
    obj: u32,
    data: &mut [u8],
) -> R<usize> {
    if api.version != 1 || api.size as usize != std::mem::size_of::<InfoApi>() {
        return Err(DrawError::Backend(crate::GfxError::Abi));
    }
    let (mut written, mut err) = (0, 0);
    // SAFETY: trusted table from the same private context, with bounded writable host storage.
    status(unsafe {
        (api.read)(
            &s.view,
            op,
            key,
            obj,
            data.as_mut_ptr(),
            data.len(),
            &mut written,
            &mut err,
        )
    })
    .map_err(DrawError::Backend)?;
    if err != 0 {
        return Err(DrawError::Guest(err));
    }
    let n = written as usize;
    if n > data.len() {
        return Err(DrawError::Backend(crate::GfxError::Abi));
    }
    Ok(n)
}
pub(crate) fn query(
    api: &InfoApi,
    s: &CurrentSurface<'_>,
    objects: &Objects,
    name: &str,
    x: [u64; 4],
    io: &mut impl ObjectIo,
) -> R<()> {
    let op = IMPORTS
        .iter()
        .position(|k| *k == name)
        .ok_or(DrawError::Unsupported)? as u32
        + 1;
    if op <= 3 {
        let key = x[0] as u32;
        let mut buf = [0u8; 16];
        let mut n = call(api, s, op, key, 0, &mut buf)?;
        // Ensure bindings return the virtual names even if host names happen to differ.
        // Application-visible implementation caps must not exceed admitted Rust paths.
        let binding = objects.query_binding(key);
        let ceiling = match key {
            0x8869 | 0x8872 | 0x8b4d => Some(8),
            0xd33 | 0x84e8 => Some(2048),
            _ => None,
        };
        if binding.is_some() || ceiling.is_some() {
            let real = if let Some(b) = binding {
                b
            } else {
                let mut i = [0; 4];
                let m = call(api, s, 1, key, 0, &mut i)?;
                if m != 4 {
                    return Err(DrawError::Backend(crate::GfxError::Abi));
                }
                u32::from_le_bytes(i).min(ceiling.unwrap())
            };
            if op == 1 {
                buf[..4].copy_from_slice(&real.to_le_bytes());
                n = 4
            } else if op == 2 {
                buf[..4].copy_from_slice(&(real as f32).to_le_bytes());
                n = 4
            } else {
                buf[0] = u8::from(real != 0);
                n = 1
            }
        }
        if x[1] == 0 || !io.writable(x[1], n) || !io.write(x[1], &buf[..n]) {
            return Err(DrawError::Memory);
        }
        return Ok(());
    }
    let h = if op == 4 {
        objects.shader(x[0] as u32)?
    } else {
        objects.program(x[0] as u32)?
    };
    let cap = super::draw::nonneg(x[1])?;
    if cap > 65536 {
        return Err(DrawError::Guest(super::draw::VALUE));
    }
    if (x[2] != 0 && !io.writable(x[2], 4)) || (cap != 0 && (x[3] == 0 || !io.writable(x[3], cap)))
    {
        return Err(DrawError::Memory);
    }
    let mut text = vec![0; cap];
    let n = call(api, s, op, 0, h, &mut text)?;
    if cap > 0 && (n >= cap || !io.write(x[3], &text[..=n])) {
        return Err(DrawError::Memory);
    }
    if x[2] != 0 && !io.write(x[2], &(n as u32).to_le_bytes()) {
        return Err(DrawError::Memory);
    }
    Ok(())
}
