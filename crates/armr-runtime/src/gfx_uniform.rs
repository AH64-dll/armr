//! Live GLES uniform setters. Register decode, type/arity table, count,
//! matrix/array staging, and AAPCS64 low-word rules live in Rust rather
//! than in parallel C++ paths. The current driver owns shader/type
//! validity and version-specific errors.
//! https://registry.khronos.org/OpenGL-Refpages/es3.0/html/glUniform.xhtml
use std::ffi::{c_char, c_void};

const MAX_BYTES: usize = 64 << 20;
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const OUT_OF_MEMORY: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Float,
    Int,
    Uint,
    Matrix,
}
#[derive(Clone, Copy)]
struct Setter {
    name: &'static [u8],
    kind: Kind,
    columns: u32,
    rows: u32,
    array: bool,
}
macro_rules! vec_setters {
    ($kind:ident, $n:literal, $scalar:literal, $array:literal) => {
        [
            Setter {
                name: concat!($scalar, "\0").as_bytes(),
                kind: Kind::$kind,
                columns: $n,
                rows: 1,
                array: false,
            },
            Setter {
                name: concat!($array, "\0").as_bytes(),
                kind: Kind::$kind,
                columns: $n,
                rows: 1,
                array: true,
            },
        ]
    };
}
const fn matrix(name: &'static [u8], columns: u32, rows: u32) -> Setter {
    Setter {
        name,
        kind: Kind::Matrix,
        columns,
        rows,
        array: true,
    }
}
const VECTORS: [[Setter; 2]; 12] = [
    vec_setters!(Float, 1, "glUniform1f", "glUniform1fv"),
    vec_setters!(Float, 2, "glUniform2f", "glUniform2fv"),
    vec_setters!(Float, 3, "glUniform3f", "glUniform3fv"),
    vec_setters!(Float, 4, "glUniform4f", "glUniform4fv"),
    vec_setters!(Int, 1, "glUniform1i", "glUniform1iv"),
    vec_setters!(Int, 2, "glUniform2i", "glUniform2iv"),
    vec_setters!(Int, 3, "glUniform3i", "glUniform3iv"),
    vec_setters!(Int, 4, "glUniform4i", "glUniform4iv"),
    vec_setters!(Uint, 1, "glUniform1ui", "glUniform1uiv"),
    vec_setters!(Uint, 2, "glUniform2ui", "glUniform2uiv"),
    vec_setters!(Uint, 3, "glUniform3ui", "glUniform3uiv"),
    vec_setters!(Uint, 4, "glUniform4ui", "glUniform4uiv"),
];
const MATRICES: [Setter; 9] = [
    matrix(b"glUniformMatrix2fv\0", 2, 2),
    matrix(b"glUniformMatrix3fv\0", 3, 3),
    matrix(b"glUniformMatrix4fv\0", 4, 4),
    matrix(b"glUniformMatrix2x3fv\0", 2, 3),
    matrix(b"glUniformMatrix2x4fv\0", 2, 4),
    matrix(b"glUniformMatrix3x2fv\0", 3, 2),
    matrix(b"glUniformMatrix3x4fv\0", 3, 4),
    matrix(b"glUniformMatrix4x2fv\0", 4, 2),
    matrix(b"glUniformMatrix4x3fv\0", 4, 3),
];
fn setter(i: u32) -> Option<Setter> {
    let i = i as usize;
    if i < VECTORS.len() * 2 {
        Some(VECTORS[i / 2][i % 2])
    } else {
        MATRICES.get(i - VECTORS.len() * 2).copied()
    }
}
#[no_mangle]
pub extern "C" fn armr_uniform_name_v1(index: u32) -> *const c_char {
    setter(index).map_or(std::ptr::null(), |s| s.name.as_ptr().cast())
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Args {
    x: [u64; 5],
    s: [u32; 4],
}
type Read = unsafe extern "C" fn(*mut c_void, u64, *mut c_void, usize) -> u32;
type Driver = unsafe extern "C" fn(*mut c_void, u32, u32, u32, i32, i32, u32, *const c_void) -> u32;
struct Call {
    setter: Setter,
    ctx: *mut c_void,
    read: Read,
    driver: Driver,
    location: i32,
    count: i32,
    transpose: u32,
    guest: u64,
    elements: usize,
}

// The values are staged in initialized, aligned Rust storage of their
// *actual shader type*. Even count=0 and location=-1 get a non-null scratch
// value, without touching guest memory. The driver checks program/version.
impl Call {
    fn invoke<T>(&self, values: &[T]) -> u32 {
        unsafe {
            (self.driver)(
                self.ctx,
                self.setter.kind as u32,
                self.setter.columns,
                self.setter.rows,
                self.location,
                if self.location == -1 {
                    self.count.min(1)
                } else {
                    self.count
                },
                self.transpose,
                values.as_ptr().cast(),
            )
        }
    }
    fn stage<T: Copy + Default>(&self, decode: impl Fn(T) -> T) -> u32 {
        let mut local = [T::default(); 16];
        if self.count == 0 || self.location == -1 {
            return self.invoke(&local);
        }
        let mut storage = Vec::new();
        let dst = if self.elements <= local.len() {
            &mut local[..self.elements]
        } else {
            if storage.try_reserve_exact(self.elements).is_err() {
                return OUT_OF_MEMORY;
            }
            storage.resize(self.elements, T::default());
            &mut storage[..]
        };
        // SAFETY: T is instantiated only with i32/u32/f32 (every bit
        // pattern valid); read callback writes exactly the bounded range.
        let read_status = unsafe {
            (self.read)(
                self.ctx,
                self.guest,
                dst.as_mut_ptr().cast(),
                std::mem::size_of_val(dst),
            )
        };
        if read_status != 0 {
            return read_status;
        }
        // ARM64 Android arrays are little endian independent of host.
        for v in dst.iter_mut() {
            *v = decode(*v);
        }
        self.invoke(dst)
    }
}

/// Dispatch a shader uniform setter. Returns a GL error, or BAD_MEMORY if
/// the guest values couldn't be copied. Callbacks are synchronous and no
/// guest address is used as a host pointer.
///
/// # Safety
/// Caller owns a readable Args and valid callback/context for this call.
/// The driver's values pointer lasts only through the callback; the guest
/// callback must respect the supplied bounded destination capacity.
#[no_mangle]
pub unsafe extern "C" fn armr_uniform_dispatch_v1(
    index: u32,
    args: *const Args,
    ctx: *mut c_void,
    driver: Option<Driver>,
    read: Option<Read>,
) -> u32 {
    let (Some(driver), Some(read)) = (driver, read) else {
        return BAD_MEMORY;
    };
    let Some(s) = setter(index) else {
        return INVALID_ENUM;
    };
    if ctx.is_null() || args.is_null() {
        return BAD_MEMORY;
    }
    let a = unsafe { args.read() };
    let count = if s.array { a.x[1] as i32 } else { 1 };
    let width = (s.columns * s.rows) as usize;
    let Some(elements) = usize::try_from(count)
        .ok()
        .and_then(|n| n.checked_mul(width))
    else {
        return INVALID_VALUE;
    };
    if elements > MAX_BYTES / 4 {
        return INVALID_VALUE;
    }
    let matrix = s.kind == Kind::Matrix;
    let c = Call {
        setter: s,
        ctx,
        read,
        driver,
        location: a.x[0] as i32,
        count,
        transpose: if matrix { u32::from(a.x[2] as u8) } else { 0 },
        guest: if matrix { a.x[3] } else { a.x[2] },
        elements,
    };
    if !s.array {
        return match s.kind {
            Kind::Float => c.invoke(&a.s.map(f32::from_bits)),
            Kind::Int => c.invoke(&std::array::from_fn::<_, 4, _>(|i| a.x[i + 1] as i32)),
            Kind::Uint => c.invoke(&std::array::from_fn::<_, 4, _>(|i| a.x[i + 1] as u32)),
            Kind::Matrix => INVALID_ENUM,
        };
    }
    match s.kind {
        Kind::Float | Kind::Matrix => c.stage(|v: f32| f32::from_bits(u32::from_le(v.to_bits()))),
        Kind::Int => c.stage(i32::from_le),
        Kind::Uint => c.stage(u32::from_le),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Rig {
        calls: u32,
        reads: u32,
        captured: Vec<u32>,
        shader_error: u32,
        addr: u64,
        bytes: Vec<u8>,
        kind: u32,
        dims: (u32, u32),
        count: i32,
        transpose: u32,
        loc: i32,
    }
    unsafe extern "C" fn read(ctx: *mut c_void, guest: u64, out: *mut c_void, size: usize) -> u32 {
        let r = unsafe { &mut *ctx.cast::<Rig>() };
        r.reads += 1;
        if guest != r.addr || r.bytes.len() != size {
            return BAD_MEMORY;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(r.bytes.as_ptr(), out.cast(), size);
        }
        0
    }
    unsafe extern "C" fn drive(
        ctx: *mut c_void,
        kind: u32,
        c: u32,
        r: u32,
        l: i32,
        n: i32,
        t: u32,
        values: *const c_void,
    ) -> u32 {
        let rig = unsafe { &mut *ctx.cast::<Rig>() };
        rig.calls += 1;
        rig.kind = kind;
        rig.dims = (c, r);
        rig.count = n;
        rig.loc = l;
        rig.transpose = t;
        let len = if l == -1 {
            0
        } else {
            (c * r * n as u32) as usize
        };
        rig.captured.clear();
        if len != 0 {
            // Read the exact staged scalar bits, without reinterpreting a
            // float/int/u32 type through an aliased Rust reference.
            let bytes = unsafe { std::slice::from_raw_parts(values.cast::<u8>(), len * 4) };
            rig.captured.extend(
                bytes
                    .chunks_exact(4)
                    .map(|v| u32::from_ne_bytes(v.try_into().unwrap())),
            );
        }
        rig.shader_error
    }
    fn dispatch(i: u32, a: &Args, r: &mut Rig) -> u32 {
        unsafe { armr_uniform_dispatch_v1(i, a, (r as *mut Rig).cast(), Some(drive), Some(read)) }
    }
    #[test]
    fn scalar_register_bits_and_checked_arrays() {
        let mut rig = Rig {
            addr: 64,
            ..Rig::default()
        };
        let mut a = Args {
            x: [
                0xdeadbeef00000004,
                0xbeef0000dead0001,
                0xbeef0000dead0002,
                0,
                0,
            ],
            s: [0x3f800000, 0xc0200000, 0x7fc12345, 0],
        };
        assert_eq!(dispatch(4, &a, &mut rig), 0); // float3 scalar
        assert_eq!(
            (rig.kind, rig.loc, rig.dims, rig.count, rig.reads),
            (0, 4, (3, 1), 1, 0)
        );
        assert_eq!(rig.captured, a.s[..3]);
        assert_eq!(dispatch(10, &a, &mut rig), 0); // signed int2
        assert_eq!(rig.kind, 1);
        assert_eq!(rig.captured, [0xdead0001, 0xdead0002]);
        assert_eq!(dispatch(18, &a, &mut rig), 0); // uint2
        assert_eq!(rig.kind, 2);
        assert_eq!(rig.captured, [0xdead0001, 0xdead0002]);
        rig.bytes = (0u32..24)
            .flat_map(|v| (v + 0x3f000000).to_le_bytes())
            .collect();
        a.x = [9, 2, 0xab01, 64, 0]; // matrix3x4, two matrices, low-byte transpose
        assert_eq!(dispatch(30, &a, &mut rig), 0);
        assert_eq!(
            (rig.kind, rig.dims, rig.count, rig.transpose, rig.reads),
            (3, (3, 4), 2, 1, 1)
        );
        assert_eq!(
            rig.captured,
            (0u32..24).map(|i| i + 0x3f000000).collect::<Vec<_>>()
        );
        let before = rig.calls;
        a.x[3] = 1;
        assert_eq!(dispatch(30, &a, &mut rig), BAD_MEMORY);
        assert_eq!(rig.calls, before);
        a.x[1] = u64::MAX;
        assert_eq!(dispatch(30, &a, &mut rig), INVALID_VALUE);
        assert_eq!(rig.calls, before);
        a.x[0] = u64::MAX;
        a.x[1] = (MAX_BYTES / 4 / 12) as u64;
        assert_eq!(dispatch(30, &a, &mut rig), 0);
        assert_eq!((rig.count, rig.reads), (1, 2)); // no array copy at location -1
        a.x[0] = 9;
        a.x[1] = 0;
        assert_eq!(dispatch(30, &a, &mut rig), 0);
        assert_eq!((rig.count, rig.reads), (0, 2));
        rig.shader_error = 0x0502;
        assert_eq!(dispatch(30, &a, &mut rig), 0x0502);
    }

    #[test]
    fn registry_has_exact_standard_setter_names() {
        use std::collections::HashSet;
        let names: HashSet<_> = (0..33).map(|i| setter(i).unwrap().name).collect();
        assert_eq!(names.len(), 33);
        assert!(setter(33).is_none());
        assert_eq!(setter(31).unwrap().columns * setter(31).unwrap().rows, 8);
        assert_eq!(std::mem::size_of::<Args>(), 56);
        assert_eq!(std::mem::align_of::<Args>(), 8);
    }
}

// All targeted setters have the identical value layout after one extra
// leading program argument. Reuse the actual typed staging path rather than
// duplicating its count/negative-location/guest-pointer/FP-width logic.
const PROGRAM_NAMES: [&[u8]; 33] = [
    b"glProgramUniform1f\0",
    b"glProgramUniform1fv\0",
    b"glProgramUniform2f\0",
    b"glProgramUniform2fv\0",
    b"glProgramUniform3f\0",
    b"glProgramUniform3fv\0",
    b"glProgramUniform4f\0",
    b"glProgramUniform4fv\0",
    b"glProgramUniform1i\0",
    b"glProgramUniform1iv\0",
    b"glProgramUniform2i\0",
    b"glProgramUniform2iv\0",
    b"glProgramUniform3i\0",
    b"glProgramUniform3iv\0",
    b"glProgramUniform4i\0",
    b"glProgramUniform4iv\0",
    b"glProgramUniform1ui\0",
    b"glProgramUniform1uiv\0",
    b"glProgramUniform2ui\0",
    b"glProgramUniform2uiv\0",
    b"glProgramUniform3ui\0",
    b"glProgramUniform3uiv\0",
    b"glProgramUniform4ui\0",
    b"glProgramUniform4uiv\0",
    b"glProgramUniformMatrix2fv\0",
    b"glProgramUniformMatrix3fv\0",
    b"glProgramUniformMatrix4fv\0",
    b"glProgramUniformMatrix2x3fv\0",
    b"glProgramUniformMatrix2x4fv\0",
    b"glProgramUniformMatrix3x2fv\0",
    b"glProgramUniformMatrix3x4fv\0",
    b"glProgramUniformMatrix4x2fv\0",
    b"glProgramUniformMatrix4x3fv\0",
];
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ProgramArgs {
    x: [u64; 6],
    s: [u32; 4],
}
type ProgramDriver =
    unsafe extern "C" fn(*mut c_void, u32, u32, u32, u32, i32, i32, u32, *const c_void) -> u32;
struct Targeted {
    context: *mut c_void,
    program: u32,
    driver: ProgramDriver,
    read: Read,
}
unsafe extern "C" fn targeted_driver(
    c: *mut c_void,
    kind: u32,
    columns: u32,
    rows: u32,
    location: i32,
    count: i32,
    trans: u32,
    values: *const c_void,
) -> u32 {
    let call = unsafe { &*c.cast::<Targeted>() };
    unsafe {
        (call.driver)(
            call.context,
            call.program,
            kind,
            columns,
            rows,
            location,
            count,
            trans,
            values,
        )
    }
}
unsafe extern "C" fn targeted_read(
    c: *mut c_void,
    address: u64,
    out: *mut c_void,
    size: usize,
) -> u32 {
    let call = unsafe { &*c.cast::<Targeted>() };
    unsafe { (call.read)(call.context, address, out, size) }
}
#[no_mangle]
pub extern "C" fn armr_program_uniform_name_v1(index: u32) -> *const c_char {
    PROGRAM_NAMES
        .get(index as usize)
        .map_or(std::ptr::null(), |name| name.as_ptr().cast())
}
/// # Safety
/// Native pointers and synchronous callbacks satisfy the same contract as
/// armr_uniform_dispatch_v1. The driver validates the actual live program;
/// guest-provided array addresses are never converted into native pointers.
#[no_mangle]
pub unsafe extern "C" fn armr_program_uniform_dispatch_v1(
    index: u32,
    args: *const ProgramArgs,
    ctx: *mut c_void,
    driver: Option<ProgramDriver>,
    read: Option<Read>,
) -> u32 {
    if PROGRAM_NAMES.get(index as usize).is_none() {
        return INVALID_ENUM;
    }
    let (Some(driver), Some(read), Some(args)) = (driver, read, unsafe { args.as_ref() }) else {
        return BAD_MEMORY;
    };
    if ctx.is_null() {
        return BAD_MEMORY;
    }
    let mut call = Targeted {
        context: ctx,
        program: args.x[0] as u32,
        driver,
        read,
    };
    let shifted = Args {
        x: args.x[1..].try_into().unwrap(),
        s: args.s,
    };
    unsafe {
        armr_uniform_dispatch_v1(
            index,
            &shifted,
            (&mut call as *mut Targeted).cast(),
            Some(targeted_driver),
            Some(targeted_read),
        )
    }
}
