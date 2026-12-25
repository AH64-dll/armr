//! Read-only guest copies of honest backend identity and a filtered API profile.
//! The native driver may expose ES3 and many extensions that the import layer
//! cannot service; do not advertise them. The vendor/renderer remain genuine.
use crate::{
    draw::DrawError,
    info::{self, InfoApi},
    CurrentSurface, GfxError,
};
pub const IMPORTS: &[&str] = &["glGetString", "eglQueryString"];
#[derive(Clone, Copy)]
pub struct Pin {
    pub address: u64,
    pub mapping: u64,
}
pub trait StringIo {
    /// Allocate in an exclusive media region, seed bytes, and set final guest
    /// permissions to R (not W/X). Never accept an already-populated mapping.
    fn insert(&mut self, slot: usize, bytes: &[u8]) -> Option<Pin>;
    /// Check mapping identity, permissions and original complete bytes. A guest
    /// must not redirect the cache by remapping or rewriting a string page.
    fn unchanged(&self, pin: Pin, bytes: &[u8]) -> bool;
}
#[derive(Default)]
pub(crate) struct Cache([Option<(Pin, Vec<u8>)>; 5]);
impl Cache {
    pub(crate) fn query(
        &mut self,
        api: &InfoApi,
        s: &CurrentSurface<'_>,
        key: u32,
        io: &mut impl StringIo,
    ) -> Result<u64, DrawError> {
        let slot = match key {
            0x1f00 => 0,
            0x1f01 => 1,
            0x1f02 => 2,
            0x8b8c => 3,
            0x1f03 => 4,
            _ => return Err(DrawError::Guest(crate::draw::ENUM)),
        };
        if let Some((pin, bytes)) = &self.0[slot] {
            if slot == 4 && extensions(api, s)? != *bytes {
                return Err(DrawError::Backend(GfxError::Abi));
            }
            return if io.unchanged(*pin, bytes) {
                Ok(pin.address)
            } else {
                Err(DrawError::Memory)
            };
        }
        let bytes = match slot {
            0 | 1 => {
                let mut b = [0; 1024];
                let n = info::call(api, s, 6, key, 0, &mut b)?;
                if n < 2 || n > b.len() || b[n - 1] != 0 || b[..n - 1].contains(&0) {
                    return Err(DrawError::Backend(GfxError::Abi));
                }
                b[..n].to_vec()
            }
            2 => b"OpenGL ES 2.0 ARMR (partial guest implementation)\0".to_vec(),
            3 => b"OpenGL ES GLSL ES 1.00 (ARMR)\0".to_vec(),
            _ => extensions(api, s)?,
        };
        let pin = io.insert(slot, &bytes).ok_or(DrawError::Memory)?;
        if pin.address == 0 || !io.unchanged(pin, &bytes) {
            return Err(DrawError::Memory);
        }
        self.0[slot] = Some((pin, bytes));
        Ok(pin.address)
    }
}

fn extensions(api: &InfoApi, s: &CurrentSurface<'_>) -> Result<Vec<u8>, DrawError> {
    let mut list = Vec::new();
    if info::etc1(api, s)? {
        list.extend_from_slice(b"GL_OES_compressed_ETC1_RGB8_texture");
    }
    if info::vao(api, s)? {
        if !list.is_empty() {
            list.push(b' ');
        }
        list.extend_from_slice(b"GL_OES_vertex_array_object");
    }
    if info::instanced(api, s)? {
        if !list.is_empty() {
            list.push(b' ');
        }
        list.extend_from_slice(b"GL_ANGLE_instanced_arrays");
    }
    list.push(0);
    Ok(list)
}
