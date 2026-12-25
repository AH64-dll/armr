//! Small, real GLES scalar import group. Consumes AAPCS64 *argument register
//! values*, not host pointers. Non-scalar imports are not silently accepted.
use crate::{status, CurrentSurface, CurrentView, Extent, GfxError, Surface};
pub const IMPORTS: [&str; 32] = [
    "glViewport",
    "glEnable",
    "glDisable",
    "glScissor",
    "glClearColor",
    "glClear",
    "glClearDepthf",
    "glDepthMask",
    "glColorMask",
    "glClearStencil",
    "glGetError",
    "glDepthRangef",
    "glStencilMask",
    "glStencilFunc",
    "glStencilOp",
    "glStencilFuncSeparate",
    "glStencilOpSeparate",
    "glStencilMaskSeparate",
    "glBlendColor",
    "glBlendFunc",
    "glBlendFuncSeparate",
    "glBlendEquation",
    "glBlendEquationSeparate",
    "glDepthFunc",
    "glCullFace",
    "glFrontFace",
    "glHint",
    "glLineWidth",
    "glPolygonOffset",
    "glSampleCoverage",
    "glFlush",
    "glFinish",
];
#[repr(C)]
pub struct ScalarCall {
    opcode: u32,
    args: [u32; 4],
}
#[repr(C)]
pub struct ScalarApi {
    pub version: u32,
    pub size: u32,
    pub execute: unsafe extern "C" fn(*const CurrentView, *const ScalarCall, *mut u32) -> i32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchError {
    Unsupported,
    Backend(GfxError),
}
// Temporarily read the default surface for the host presenter without changing
// the guest-visible FBO. An unexpected native binding is a host error.
pub(crate) fn switch_framebuffer(
    api: &ScalarApi,
    s: &CurrentSurface<'_>,
    expected: u32,
    new: u32,
) -> Result<(), GfxError> {
    let call = ScalarCall {
        opcode: 0x1003,
        args: [expected, new, 0, 0],
    };
    let mut error = 0;
    // SAFETY: the authenticated scalar table and checked current surface belong to this session.
    status(unsafe { (api.execute)(&s.view, &call, &mut error) })?;
    if error != 0 {
        return Err(GfxError::DriverGl);
    }
    Ok(())
}
pub struct ScalarGles<'a> {
    api: &'a ScalarApi,
    surface: CurrentSurface<'a>,
    pub(crate) errors: [u32; 8],
}
impl<'a> ScalarGles<'a> {
    /// # Safety
    /// `api` must come from the same linked native library as the supplied
    /// surface and outlive the borrow. Use one dispatcher per private context;
    /// do not interleave direct guest GL commands bypassing error recording.
    pub unsafe fn new(
        api: &'a ScalarApi,
        surface: CurrentSurface<'a>,
    ) -> Result<Self, DispatchError> {
        if api.version != 1 || api.size as usize != std::mem::size_of::<ScalarApi>() {
            return Err(DispatchError::Backend(GfxError::Abi));
        }
        Ok(Self {
            api,
            surface,
            errors: [0; 8],
        })
    }
    /// GPRs X0:3 supply 32-bit scalar integers; the *low 32 bits of V0:3*
    /// supply floats. Returning a GL error is guest behavior, not host success
    /// if a context or native boundary is missing.
    pub fn dispatch(
        &mut self,
        name: &str,
        x: [u64; 4],
        v_lo: [u64; 4],
    ) -> Result<u32, DispatchError> {
        let opcode = IMPORTS
            .iter()
            .position(|s| *s == name)
            .ok_or(DispatchError::Unsupported)? as u32
            + 1;
        if name == "glGetError" {
            self.surface.extent().map_err(DispatchError::Backend)?;
            if self.errors[0] == 0 {
                return Ok(0);
            }
            let r = self.errors[0];
            self.errors.rotate_left(1);
            self.errors[7] = 0;
            return Ok(r);
        }
        let regs = if name == "glSampleCoverage" {
            // AAPCS64 uses independent GP and FP argument banks.
            [v_lo[0], x[0], 0, 0]
        } else if matches!(
            name,
            "glClearColor"
                | "glClearDepthf"
                | "glDepthRangef"
                | "glBlendColor"
                | "glLineWidth"
                | "glPolygonOffset"
        ) {
            v_lo
        } else {
            x
        };
        let call = ScalarCall {
            opcode,
            args: regs.map(|x| x as u32),
        };
        let mut err = 0;
        // SAFETY: C adapter validates the bound context and reads only this
        // fixed-size record. Error storage is writable for a single GLenum.
        status(unsafe { (self.api.execute)(&self.surface.view, &call, &mut err) })
            .map_err(DispatchError::Backend)?;
        if err != 0 && !self.errors.contains(&err) {
            // ES defines a small finite set of sticky errors; repeated errors
            // coalesce. Unknown extra driver states must not silently succeed.
            let slot = self
                .errors
                .iter_mut()
                .find(|e| **e == 0)
                .ok_or(DispatchError::Backend(GfxError::DriverGl))?;
            *slot = err;
        }
        Ok(0)
    }
}

impl Surface for ScalarGles<'_> {
    fn extent(&self) -> Result<Extent, GfxError> {
        self.surface.extent()
    }
    fn read_rgba(&mut self, out: &mut [u8]) -> Result<(), GfxError> {
        self.surface.read_rgba(out)
    }
    fn swap(&mut self) -> Result<(), GfxError> {
        self.surface.swap()
    }
}
