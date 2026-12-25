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
    "glGetShaderSource",
    "glGetVertexAttribfv",
    "glGetShaderPrecisionFormat",
    "glGetActiveUniform",
    "glGetActiveAttrib",
    "glGetAttachedShaders",
    "glGetUniformfv",
    "glGetUniformiv",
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
pub(crate) fn etc1(api: &InfoApi, s: &CurrentSurface<'_>) -> R<bool> {
    let mut b = [0; 4];
    if call(api, s, 15, 0, 0, &mut b)? != 4 {
        return Err(DrawError::Backend(crate::GfxError::Abi));
    }
    match u32::from_le_bytes(b) {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(DrawError::Backend(crate::GfxError::Abi)),
    }
}
pub(crate) fn vao(api: &InfoApi, s: &CurrentSurface<'_>) -> R<bool> {
    let mut b = [0; 4];
    if call(api, s, 16, 0, 0, &mut b)? != 4 {
        return Err(DrawError::Backend(crate::GfxError::Abi));
    }
    match u32::from_le_bytes(b) {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(DrawError::Backend(crate::GfxError::Abi)),
    }
}
pub(crate) fn instanced(api: &InfoApi, s: &CurrentSurface<'_>) -> R<bool> {
    let mut b = [0; 4];
    if call(api, s, 17, 0, 0, &mut b)? != 4 {
        return Err(DrawError::Backend(crate::GfxError::Abi));
    }
    match u32::from_le_bytes(b) {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(DrawError::Backend(crate::GfxError::Abi)),
    }
}
pub(crate) fn query(
    api: &InfoApi,
    s: &CurrentSurface<'_>,
    objects: &Objects,
    name: &str,
    x: [u64; 8],
    io: &mut impl ObjectIo,
) -> R<()> {
    let slot = IMPORTS
        .iter()
        .position(|k| *k == name)
        .ok_or(DrawError::Unsupported)? as u32
        + 1;
    let op = slot + u32::from(slot >= 6); // ABI op6 continues to serve string queries.
    if matches!(op, 10 | 11) {
        let h = objects.program(x[0] as u32)?;
        let cap = super::draw::nonneg(x[2])?;
        if cap > 65536 - 12 {
            return Err(DrawError::Guest(super::draw::VALUE));
        }
        if x[3..6].iter().any(|p| *p != 0 && !io.writable(*p, 4))
            || (cap != 0 && (x[6] == 0 || !io.writable(x[6], cap)))
        {
            return Err(DrawError::Memory);
        }
        let mut b = vec![0; cap + 12];
        let n = call(api, s, op, x[1] as u32, h, &mut b)?;
        if n < 12 {
            return Err(DrawError::Backend(crate::GfxError::Abi));
        }
        let len = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
        if (cap == 0 && (n != 12 || len != 0))
            || (cap != 0 && (len >= cap || n != 13 + len || b[12 + len] != 0))
        {
            return Err(DrawError::Backend(crate::GfxError::Abi));
        }
        for (i, p) in x[3..6].iter().enumerate() {
            if *p != 0 && !io.write(*p, &b[i * 4..i * 4 + 4]) {
                return Err(DrawError::Memory);
            }
        }
        if cap != 0 && !io.write(x[6], &b[12..n]) {
            return Err(DrawError::Memory);
        }
        return Ok(());
    }
    if op == 12 {
        let h = objects.program(x[0] as u32)?;
        let max = super::draw::nonneg(x[1])?;
        if max > super::draw::MAX_OBJS {
            return Err(DrawError::Guest(super::draw::VALUE));
        }
        if (x[2] != 0 && !io.writable(x[2], 4))
            || (max != 0 && (x[3] == 0 || !io.writable(x[3], max * 4)))
        {
            return Err(DrawError::Memory);
        }
        let mut b = vec![0; max * 4];
        let n = call(api, s, op, max as u32, h, &mut b)?;
        if n % 4 != 0 {
            return Err(DrawError::Backend(crate::GfxError::Abi));
        }
        // Translate every native object before any guest output.
        for bytes in b[..n].chunks_exact_mut(4) {
            let native = u32::from_le_bytes(bytes.try_into().unwrap());
            bytes.copy_from_slice(&objects.virtual_shader(native)?.to_le_bytes());
        }
        if n != 0 && !io.write(x[3], &b[..n]) {
            return Err(DrawError::Memory);
        }
        if x[2] != 0 && !io.write(x[2], &(n as u32 / 4).to_le_bytes()) {
            return Err(DrawError::Memory);
        }
        return Ok(());
    }
    if matches!(op, 13 | 14) {
        let h = objects.program(x[0] as u32)?;
        let mut b = [0u8; 64];
        let n = call(api, s, op, x[1] as u32, h, &mut b)?;
        if !matches!(n, 4 | 8 | 12 | 16 | 36 | 64) {
            return Err(DrawError::Backend(crate::GfxError::Abi));
        }
        if x[2] == 0 || !io.writable(x[2], n) || !io.write(x[2], &b[..n]) {
            return Err(DrawError::Memory);
        }
        return Ok(());
    }
    if op == 8 {
        if x[0] >= 8 {
            return Err(DrawError::Guest(super::draw::VALUE));
        }
        let mut buf = [0u8; 16];
        let n = call(api, s, op, x[1] as u32, x[0] as u32, &mut buf)?;
        if x[1] as u32 == 0x889f {
            let guest = objects.vertex_binding(x[0] as usize)?;
            buf[..4].copy_from_slice(&(guest as f32).to_le_bytes());
        }
        if x[2] == 0 || !io.writable(x[2], n) || !io.write(x[2], &buf[..n]) {
            return Err(DrawError::Memory);
        }
        return Ok(());
    }
    if op == 9 {
        if x[2] == 0 || x[3] == 0 || !io.writable(x[2], 8) || !io.writable(x[3], 4) {
            return Err(DrawError::Memory);
        }
        let mut buf = [0; 12];
        if call(api, s, op, x[0] as u32, x[1] as u32, &mut buf)? != 12 {
            return Err(DrawError::Backend(crate::GfxError::Abi));
        }
        if !io.write(x[2], &buf[..8]) || !io.write(x[3], &buf[8..]) {
            return Err(DrawError::Memory);
        }
        return Ok(());
    }
    if op <= 3 {
        let key = x[0] as u32;
        if matches!(key, 0x86a2 | 0x86a3) {
            let supports = etc1(api, s)?;
            if key == 0x86a3 && !supports {
                return Ok(());
            }
            let n = if key == 0x86a2 {
                u32::from(supports)
            } else {
                crate::texture::ETC1
            };
            let b = if op == 1 {
                n.to_le_bytes()
            } else if op == 2 {
                (n as f32).to_le_bytes()
            } else {
                [u8::from(n != 0), 0, 0, 0]
            };
            let width = if op == 3 { 1 } else { 4 };
            if x[1] == 0 || !io.writable(x[1], width) || !io.write(x[1], &b[..width]) {
                return Err(DrawError::Memory);
            }
            return Ok(());
        }
        let mut buf = [0u8; 16];
        let mut n = call(api, s, op, key, 0, &mut buf)?;
        // Ensure bindings return the virtual names even if host names happen to differ.
        // Application-visible implementation caps must not exceed admitted Rust paths.
        let binding = objects.query_binding(key);
        let ceiling = match key {
            0x8869 | 0x8872 | 0x8b4d | 0x8b4c => Some(8),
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
    let h = if op == 4 || op == 7 {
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
