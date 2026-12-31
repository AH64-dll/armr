//! Core GLES3.1 separable program pipeline containers. The real driver
//! owns linking, stage/type validity and state. Rust owns bounded guest
//! marshalling and context-scoped generated names; never expose guest
//! addresses to driver pointers.
use crate::gfx_state::{
    armr_render_names_count_v1, armr_render_names_has_v1, armr_render_names_register_v1,
    armr_render_names_remove_v1, ArmrRenderNames,
};
use std::ffi::{c_char, c_void};
const GEN: u32 = 0;
const DELETE: u32 = 1;
const IS: u32 = 2;
const BIND: u32 = 3;
const STAGES: u32 = 4;
const ACTIVE: u32 = 5;
const VALIDATE: u32 = 6;
const GET: u32 = 7;
const LOG: u32 = 8;
const CREATE: u32 = 9;
const MAX_NAMES: usize = 4096;
const MAX_LOG: usize = 1 << 20;
const MAX_STRINGS: usize = 256;
const MAX_SOURCE: usize = 1 << 20;
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const OUT_OF_MEMORY: u32 = 0x0505;
pub const BAD_MEMORY: u32 = u32::MAX;
const NAMES: [&[u8]; 10] = [
    b"glGenProgramPipelines\0",
    b"glDeleteProgramPipelines\0",
    b"glIsProgramPipeline\0",
    b"glBindProgramPipeline\0",
    b"glUseProgramStages\0",
    b"glActiveShaderProgram\0",
    b"glValidateProgramPipeline\0",
    b"glGetProgramPipelineiv\0",
    b"glGetProgramPipelineInfoLog\0",
    b"glCreateShaderProgramv\0",
];
#[no_mangle]
pub extern "C" fn armr_pipeline_name_v1(op: u32) -> *const c_char {
    NAMES
        .get(op as usize)
        .map_or(std::ptr::null(), |n| n.as_ptr().cast())
}
#[repr(C)]
pub struct DriverCall {
    pub args: [u64; 8],
    pub input: *const c_void,
    pub output: *mut c_void,
    pub written: *mut i32,
    pub result: *mut u64,
}
type Driver = unsafe extern "C" fn(*mut c_void, u32, *const DriverCall) -> u32;
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> i32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
type Length = unsafe extern "C" fn(*mut c_void, u64, usize, *mut usize) -> i32;
struct Pipeline {
    registry: *mut ArmrRenderNames,
    scope: u64,
    context: *mut c_void,
    driver: Driver,
    read: Read,
    write: Write,
    length: Length,
}
impl Pipeline {
    fn owns(&self, name: u32) -> bool {
        unsafe { armr_render_names_has_v1(self.registry, self.scope, name) != 0 }
    }
    fn remove(&self, name: u32) {
        unsafe { armr_render_names_remove_v1(self.registry, self.scope, name) }
    }
    fn drive(
        &self,
        op: u32,
        args: [u64; 8],
        input: *const c_void,
        output: *mut c_void,
        written: &mut i32,
        result: &mut u64,
    ) -> u32 {
        unsafe {
            (self.driver)(
                self.context,
                op,
                &DriverCall {
                    args,
                    input,
                    output,
                    written,
                    result,
                },
            )
        }
    }
    fn readable(&self, address: u64, dst: &mut [u8]) -> bool {
        dst.is_empty()
            || (address != 0
                && address.checked_add((dst.len() - 1) as u64).is_some()
                && unsafe {
                    (self.read)(self.context, address, dst.as_mut_ptr().cast(), dst.len()) != 0
                })
    }
    fn writable(&self, address: u64, len: usize) -> bool {
        len == 0
            || (address != 0
                && address.checked_add((len - 1) as u64).is_some()
                && unsafe { (self.write)(self.context, address, std::ptr::null(), len) != 0 })
    }
    fn publish(&self, address: u64, src: &[u8]) -> bool {
        src.is_empty()
            || unsafe { (self.write)(self.context, address, src.as_ptr().cast(), src.len()) != 0 }
    }
    fn count(value: u64, max: usize) -> Option<usize> {
        usize::try_from(value as i32).ok().filter(|&n| n <= max)
    }
    fn execute(&self, op: u32, mut args: [u64; 8], result: &mut u64) -> u32 {
        *result = 0;
        let mut written = 0;
        match op {
            GEN => {
                let Some(n) = Self::count(args[0], MAX_NAMES) else {
                    return INVALID_VALUE;
                };
                if n == 0 {
                    return 0;
                }
                if unsafe { armr_render_names_count_v1(self.registry, self.scope) } + n > MAX_NAMES
                {
                    return OUT_OF_MEMORY;
                }
                if !self.writable(args[1], n * 4) {
                    return BAD_MEMORY;
                }
                let mut names = vec![0u32; n];
                let status = self.drive(
                    GEN,
                    args,
                    std::ptr::null(),
                    names.as_mut_ptr().cast(),
                    &mut written,
                    result,
                );
                if status != 0 {
                    return status;
                }
                if unsafe {
                    armr_render_names_register_v1(self.registry, self.scope, names.as_ptr(), n)
                } == 0
                {
                    // The driver must return fresh nonzero unique names.
                    // Do not delete an already-owned name if its contract breaks.
                    names.retain(|&name| name != 0 && !self.owns(name));
                    names.sort_unstable();
                    names.dedup();
                    args[0] = names.len() as u64;
                    let _ = self.drive(
                        DELETE,
                        args,
                        names.as_ptr().cast(),
                        std::ptr::null_mut(),
                        &mut written,
                        result,
                    );
                    return OUT_OF_MEMORY;
                }
                let bytes: Vec<u8> = names.iter().flat_map(|name| name.to_le_bytes()).collect();
                if !self.publish(args[1], &bytes) {
                    let _ = self.drive(
                        DELETE,
                        args,
                        names.as_ptr().cast(),
                        std::ptr::null_mut(),
                        &mut written,
                        result,
                    );
                    for name in names {
                        self.remove(name);
                    }
                    return BAD_MEMORY;
                }
                0
            }
            DELETE => {
                let Some(n) = Self::count(args[0], MAX_NAMES) else {
                    return INVALID_VALUE;
                };
                let mut raw = vec![0u8; n * 4];
                if !self.readable(args[1], &mut raw) {
                    return BAD_MEMORY;
                }
                let mut names: Vec<u32> = raw
                    .chunks_exact(4)
                    .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
                    .filter(|&id| self.owns(id))
                    .collect();
                if names.is_empty() {
                    return 0;
                }
                names.sort_unstable();
                names.dedup();
                args[0] = names.len() as u64;
                let status = self.drive(
                    DELETE,
                    args,
                    names.as_ptr().cast(),
                    std::ptr::null_mut(),
                    &mut written,
                    result,
                );
                if status == 0 {
                    for name in names {
                        self.remove(name);
                    }
                }
                status
            }
            IS | BIND | STAGES | ACTIVE | VALIDATE | GET | LOG => {
                let name = args[0] as u32;
                if op == IS && !self.owns(name) {
                    return 0;
                }
                if !(self.owns(name) || op == BIND && name == 0) {
                    return INVALID_OPERATION;
                }
                if op == GET {
                    if !self.writable(args[2], 4) {
                        return BAD_MEMORY;
                    }
                    let mut scalar = 0i32;
                    let status = self.drive(
                        op,
                        args,
                        std::ptr::null(),
                        (&mut scalar as *mut i32).cast(),
                        &mut written,
                        result,
                    );
                    return if status != 0 {
                        status
                    } else if self.publish(args[2], &scalar.to_le_bytes()) {
                        0
                    } else {
                        BAD_MEMORY
                    };
                }
                if op == LOG {
                    let Some(n) = Self::count(args[1], MAX_LOG) else {
                        return INVALID_VALUE;
                    };
                    if (args[2] != 0 && !self.writable(args[2], 4)) || !self.writable(args[3], n) {
                        return BAD_MEMORY;
                    }
                    let mut log = vec![0u8; n.max(1)];
                    let status = self.drive(
                        op,
                        args,
                        std::ptr::null(),
                        log.as_mut_ptr().cast(),
                        &mut written,
                        result,
                    );
                    if status != 0 {
                        return status;
                    }
                    let Ok(len) = usize::try_from(written) else {
                        return INVALID_OPERATION;
                    };
                    if (n == 0 && len != 0) || (n > 0 && (len >= n || log[len] != 0)) {
                        return INVALID_OPERATION;
                    }
                    if (n > 0 && !self.publish(args[3], &log[..len + 1]))
                        || (args[2] != 0 && !self.publish(args[2], &written.to_le_bytes()))
                    {
                        return BAD_MEMORY;
                    }
                    return 0;
                }
                self.drive(
                    op,
                    args,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    &mut written,
                    result,
                )
            }
            CREATE => {
                let Some(n) = Self::count(args[1], MAX_STRINGS) else {
                    return INVALID_VALUE;
                };
                let mut pointers = vec![0u8; n * 8];
                if !self.readable(args[2], &mut pointers) {
                    return BAD_MEMORY;
                }
                let mut strings = Vec::with_capacity(n);
                let mut total = 0;
                for p in pointers.chunks_exact(8) {
                    let addr = u64::from_le_bytes(p.try_into().unwrap());
                    let mut length = 0usize;
                    let remaining = MAX_SOURCE - total;
                    if addr == 0
                        || remaining == 0
                        || unsafe { (self.length)(self.context, addr, remaining, &mut length) } == 0
                        || length >= remaining
                    {
                        return BAD_MEMORY;
                    }
                    let mut src = vec![0u8; length + 1];
                    if !self.readable(addr, &mut src)
                        || src[length] != 0
                        || src[..length].contains(&0)
                    {
                        return BAD_MEMORY;
                    }
                    total += src.len();
                    strings.push(src);
                }
                let host: Vec<*const c_char> = strings.iter().map(|s| s.as_ptr().cast()).collect();
                self.drive(
                    CREATE,
                    args,
                    host.as_ptr().cast(),
                    std::ptr::null_mut(),
                    &mut written,
                    result,
                )
            }
            _ => INVALID_ENUM,
        }
    }
}
/// # Safety
/// Live native registry held under its owning context lock; callbacks copy
/// bounded guest addresses to/from the provided initialized host buffers.
#[no_mangle]
pub unsafe extern "C" fn armr_pipeline_dispatch_v1(
    registry: *mut ArmrRenderNames,
    scope: u64,
    op: u32,
    args: *const u64,
    result: &mut u64,
    context: *mut c_void,
    driver: Option<Driver>,
    read: Option<Read>,
    write: Option<Write>,
    length: Option<Length>,
) -> u32 {
    let (Some(driver), Some(read), Some(write), Some(length)) = (driver, read, write, length)
    else {
        return BAD_MEMORY;
    };
    if registry.is_null() || scope == 0 || context.is_null() || args.is_null() {
        return BAD_MEMORY;
    }
    let args = unsafe { std::slice::from_raw_parts(args, 8) }
        .try_into()
        .unwrap();
    Pipeline {
        registry,
        scope,
        context,
        driver,
        read,
        write,
        length,
    }
    .execute(op, args, result)
}
