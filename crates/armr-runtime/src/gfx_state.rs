//! GLES state query shape and bounded result marshalling.
//! Numeric pnames cross-checked against the Khronos gl.xml registry
//! (snapshot SHA-256 b9ca2cfa5c676e901c20d34af3407f1687cde0f1336a5ff7a8974d04c7494ad3),
//! GLES 3.0 glGet reference, and GLES2/3.2 headers. The active driver
//! determines validity for its API/extension set. Unknown output shapes
//! are not guessed as scalars.
use std::ffi::c_void;
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const OOM: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;
const MAX_VECTOR: usize = 16384;

/// GL error flags belong to a real context. A bounded FIFO preserves
/// distinct observed flags until the guest consumes them; duplicates coalesce
/// like native GL. Core error enums fit easily; cap additional extension flags.
#[derive(Default)]
struct GlErrorFlags {
    flags: [u32; 16],
    len: usize,
}
impl GlErrorFlags {
    fn latch(&mut self, error: u32) {
        if self.len < self.flags.len() && !self.flags[..self.len].contains(&error) {
            self.flags[self.len] = error;
            self.len += 1;
        }
    }
    fn take(&mut self) -> u32 {
        if self.len == 0 {
            return 0;
        }
        let first = self.flags[0];
        self.flags.copy_within(1..self.len, 0);
        self.len -= 1;
        self.flags[self.len] = 0;
        first
    }
}
pub struct ArmrGlErrors(std::collections::BTreeMap<u64, GlErrorFlags>);

#[no_mangle]
pub extern "C" fn armr_gl_errors_new_v1() -> *mut ArmrGlErrors {
    Box::into_raw(Box::new(ArmrGlErrors(Default::default())))
}

/// # Safety
/// Null or an exclusively owned table; no native call may access it afterward.
#[no_mangle]
pub unsafe extern "C" fn armr_gl_errors_drop_v1(table: *mut ArmrGlErrors) {
    if !table.is_null() {
        drop(unsafe { Box::from_raw(table) });
    }
}

/// # Safety
/// Null or an exclusively borrowed live table. Native renderer serializes
/// accesses, and context is a real current EGL context identity.
#[no_mangle]
pub unsafe extern "C" fn armr_gl_errors_latch_v1(
    table: *mut ArmrGlErrors,
    context: u64,
    error: u32,
) {
    if context != 0 && error != 0 && error != u32::MAX {
        if let Some(t) = unsafe { table.as_mut() } {
            t.0.entry(context).or_default().latch(error);
        }
    }
}

/// # Safety
/// Null or exclusively borrowed live table.
#[no_mangle]
pub unsafe extern "C" fn armr_gl_errors_take_v1(table: *mut ArmrGlErrors, context: u64) -> u32 {
    let Some(t) = (unsafe { table.as_mut() }) else {
        return 0;
    };
    let Some(flags) = t.0.get_mut(&context) else {
        return 0;
    };
    let error = flags.take();
    if flags.len == 0 {
        t.0.remove(&context);
    }
    error
}

/// # Safety
/// Null or exclusively borrowed table after real EGL context destruction.
#[no_mangle]
pub unsafe extern "C" fn armr_gl_errors_forget_v1(table: *mut ArmrGlErrors, context: u64) {
    if let Some(t) = unsafe { table.as_mut() } {
        t.0.remove(&context);
    }
}

/// GLES1 fixed-function toggles used by the legacy translation path. Modern
/// raster capabilities (scissor, cull, depth, dither, blend) are not here.
/// Only a driver's INVALID_ENUM on one of these exact names is tolerated.
#[no_mangle]
pub extern "C" fn armr_gles_legacy_capability_v1(capability: u32) -> i32 {
    i32::from(matches!(
        capability,
        0x0b50 | 0x0b60 | 0x0bc0 | 0x0c60 | 0x0c61 | 0x0c62 | 0x0de1
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Fixed(usize),
    Count(u32),
}
fn shape(pname: u32) -> Option<Shape> {
    Some(match pname {
        0x0b70 => Shape::Fixed(2),
        0x0ba2 => Shape::Fixed(4),
        0x0c10 => Shape::Fixed(4),
        0x0c22 => Shape::Fixed(4),
        0x0c23 => Shape::Fixed(4),
        0x0d3a => Shape::Fixed(2),
        0x8005 => Shape::Fixed(4),
        0x825d => Shape::Fixed(2),
        0x846d => Shape::Fixed(2),
        0x846e => Shape::Fixed(2),
        0x92be => Shape::Fixed(8),
        0x9381 => Shape::Fixed(2),
        0x86a3 => Shape::Count(0x86a2),
        0x87ff => Shape::Count(0x87fe),
        0x8df8 => Shape::Count(0x8df9),
        _ if SCALAR.binary_search(&pname).is_ok() || (0x8825..=0x8834).contains(&pname) => {
            Shape::Fixed(1)
        }
        _ => return None,
    })
}
const SCALAR: &[u32] = &[
    0x0507, // GL_CONTEXT_LOST
    0x0b21, // GL_LINE_WIDTH
    0x0b44, // GL_CULL_FACE
    0x0b45, // GL_CULL_FACE_MODE
    0x0b46, // GL_FRONT_FACE
    0x0b71, // GL_DEPTH_TEST
    0x0b72, // GL_DEPTH_WRITEMASK
    0x0b73, // GL_DEPTH_CLEAR_VALUE
    0x0b74, // GL_DEPTH_FUNC
    0x0b90, // GL_STENCIL_TEST
    0x0b91, // GL_STENCIL_CLEAR_VALUE
    0x0b92, // GL_STENCIL_FUNC
    0x0b93, // GL_STENCIL_VALUE_MASK
    0x0b94, // GL_STENCIL_FAIL
    0x0b95, // GL_STENCIL_PASS_DEPTH_FAIL
    0x0b96, // GL_STENCIL_PASS_DEPTH_PASS
    0x0b97, // GL_STENCIL_REF
    0x0b98, // GL_STENCIL_WRITEMASK
    0x0bd0, // GL_DITHER
    0x0be2, // GL_BLEND
    0x0c02, // GL_READ_BUFFER
    0x0c11, // GL_SCISSOR_TEST
    0x0cf2, // GL_UNPACK_ROW_LENGTH
    0x0cf3, // GL_UNPACK_SKIP_ROWS
    0x0cf4, // GL_UNPACK_SKIP_PIXELS
    0x0cf5, // GL_UNPACK_ALIGNMENT
    0x0d02, // GL_PACK_ROW_LENGTH
    0x0d03, // GL_PACK_SKIP_ROWS
    0x0d04, // GL_PACK_SKIP_PIXELS
    0x0d05, // GL_PACK_ALIGNMENT
    0x0d33, // GL_MAX_TEXTURE_SIZE
    0x0d50, // GL_SUBPIXEL_BITS
    0x0d52, // GL_RED_BITS
    0x0d53, // GL_GREEN_BITS
    0x0d54, // GL_BLUE_BITS
    0x0d55, // GL_ALPHA_BITS
    0x0d56, // GL_DEPTH_BITS
    0x0d57, // GL_STENCIL_BITS
    0x0de1, // GL_TEXTURE_2D
    0x2a00, // GL_POLYGON_OFFSET_UNITS
    0x8009, // GL_BLEND_EQUATION
    0x8037, // GL_POLYGON_OFFSET_FILL
    0x8038, // GL_POLYGON_OFFSET_FACTOR
    0x8069, // GL_TEXTURE_BINDING_2D
    0x806a, // GL_TEXTURE_BINDING_3D
    0x806d, // GL_UNPACK_SKIP_IMAGES
    0x806e, // GL_UNPACK_IMAGE_HEIGHT
    0x8073, // GL_MAX_3D_TEXTURE_SIZE
    0x8074, // GL_VERTEX_ARRAY
    0x809e, // GL_SAMPLE_ALPHA_TO_COVERAGE
    0x809f, // GL_SAMPLE_ALPHA_TO_ONE
    0x80a0, // GL_SAMPLE_COVERAGE
    0x80a8, // GL_SAMPLE_BUFFERS
    0x80a9, // GL_SAMPLES
    0x80aa, // GL_SAMPLE_COVERAGE_VALUE
    0x80ab, // GL_SAMPLE_COVERAGE_INVERT
    0x80c8, // GL_BLEND_DST_RGB
    0x80c9, // GL_BLEND_SRC_RGB
    0x80ca, // GL_BLEND_DST_ALPHA
    0x80cb, // GL_BLEND_SRC_ALPHA
    0x80e8, // GL_MAX_ELEMENTS_VERTICES
    0x80e9, // GL_MAX_ELEMENTS_INDICES
    0x8192, // GL_GENERATE_MIPMAP_HINT
    0x821b, // GL_MAJOR_VERSION
    0x821c, // GL_MINOR_VERSION
    0x821d, // GL_NUM_EXTENSIONS
    0x821e, // GL_CONTEXT_FLAGS
    0x8242, // GL_DEBUG_OUTPUT_SYNCHRONOUS
    0x8243, // GL_DEBUG_NEXT_LOGGED_MESSAGE_LENGTH
    0x8256, // GL_RESET_NOTIFICATION_STRATEGY
    0x825a, // GL_PROGRAM_PIPELINE_BINDING
    0x825b, // GL_MAX_VIEWPORTS_NV
    0x825c, // GL_VIEWPORT_SUBPIXEL_BITS_NV
    0x825e, // GL_LAYER_PROVOKING_VERTEX
    0x8262, // GL_MAX_COMPUTE_SHARED_MEMORY_SIZE
    0x8263, // GL_MAX_COMPUTE_UNIFORM_COMPONENTS
    0x8264, // GL_MAX_COMPUTE_ATOMIC_COUNTER_BUFFERS
    0x8265, // GL_MAX_COMPUTE_ATOMIC_COUNTERS
    0x8266, // GL_MAX_COMBINED_COMPUTE_UNIFORM_COMPONENTS
    0x826c, // GL_MAX_DEBUG_GROUP_STACK_DEPTH
    0x826d, // GL_DEBUG_GROUP_STACK_DEPTH
    0x826e, // GL_MAX_UNIFORM_LOCATIONS
    0x82d4, // GL_VERTEX_ATTRIB_BINDING
    0x82d6, // GL_VERTEX_BINDING_DIVISOR
    0x82d7, // GL_VERTEX_BINDING_OFFSET
    0x82d8, // GL_VERTEX_BINDING_STRIDE
    0x82d9, // GL_MAX_VERTEX_ATTRIB_RELATIVE_OFFSET
    0x82da, // GL_MAX_VERTEX_ATTRIB_BINDINGS
    0x82e5, // GL_MAX_VERTEX_ATTRIB_STRIDE
    0x82e8, // GL_MAX_LABEL_LENGTH
    0x82e9, // GL_NUM_SHADING_LANGUAGE_VERSIONS
    0x84e0, // GL_ACTIVE_TEXTURE
    0x84e2, // GL_MAX_TEXTURE_UNITS
    0x84e8, // GL_MAX_RENDERBUFFER_SIZE
    0x84fd, // GL_MAX_TEXTURE_LOD_BIAS
    0x84ff, // GL_MAX_TEXTURE_MAX_ANISOTROPY
    0x8514, // GL_TEXTURE_BINDING_CUBE_MAP
    0x851c, // GL_MAX_CUBE_MAP_TEXTURE_SIZE
    0x85b5, // GL_VERTEX_ARRAY_BINDING
    0x86a2, // GL_NUM_COMPRESSED_TEXTURE_FORMATS
    0x87fe, // GL_NUM_PROGRAM_BINARY_FORMATS
    0x8800, // GL_STENCIL_BACK_FUNC
    0x8801, // GL_STENCIL_BACK_FAIL
    0x8802, // GL_STENCIL_BACK_PASS_DEPTH_FAIL
    0x8803, // GL_STENCIL_BACK_PASS_DEPTH_PASS
    0x8824, // GL_MAX_DRAW_BUFFERS
    0x883d, // GL_BLEND_EQUATION_ALPHA
    0x8869, // GL_MAX_VERTEX_ATTRIBS
    0x886c, // GL_MAX_TESS_CONTROL_INPUT_COMPONENTS
    0x886d, // GL_MAX_TESS_EVALUATION_INPUT_COMPONENTS
    0x8872, // GL_MAX_TEXTURE_IMAGE_UNITS
    0x8894, // GL_ARRAY_BUFFER_BINDING
    0x8895, // GL_ELEMENT_ARRAY_BUFFER_BINDING
    0x889f, // GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING
    0x88ed, // GL_PIXEL_PACK_BUFFER_BINDING
    0x88ef, // GL_PIXEL_UNPACK_BUFFER_BINDING
    0x88ff, // GL_MAX_ARRAY_TEXTURE_LAYERS
    0x8904, // GL_MIN_PROGRAM_TEXEL_OFFSET
    0x8905, // GL_MAX_PROGRAM_TEXEL_OFFSET
    0x8919, // GL_SAMPLER_BINDING
    0x8a28, // GL_UNIFORM_BUFFER_BINDING
    0x8a29, // GL_UNIFORM_BUFFER_START
    0x8a2a, // GL_UNIFORM_BUFFER_SIZE
    0x8a2b, // GL_MAX_VERTEX_UNIFORM_BLOCKS
    0x8a2c, // GL_MAX_GEOMETRY_UNIFORM_BLOCKS
    0x8a2d, // GL_MAX_FRAGMENT_UNIFORM_BLOCKS
    0x8a2e, // GL_MAX_COMBINED_UNIFORM_BLOCKS
    0x8a2f, // GL_MAX_UNIFORM_BUFFER_BINDINGS
    0x8a30, // GL_MAX_UNIFORM_BLOCK_SIZE
    0x8a31, // GL_MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS
    0x8a32, // GL_MAX_COMBINED_GEOMETRY_UNIFORM_COMPONENTS
    0x8a33, // GL_MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS
    0x8a34, // GL_UNIFORM_BUFFER_OFFSET_ALIGNMENT
    0x8a3f, // GL_UNIFORM_BLOCK_BINDING
    0x8b49, // GL_MAX_FRAGMENT_UNIFORM_COMPONENTS
    0x8b4a, // GL_MAX_VERTEX_UNIFORM_COMPONENTS
    0x8b4b, // GL_MAX_VARYING_COMPONENTS
    0x8b4c, // GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS
    0x8b4d, // GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS
    0x8b8b, // GL_FRAGMENT_SHADER_DERIVATIVE_HINT
    0x8b8d, // GL_CURRENT_PROGRAM
    0x8b9a, // GL_IMPLEMENTATION_COLOR_READ_TYPE
    0x8b9b, // GL_IMPLEMENTATION_COLOR_READ_FORMAT
    0x8c1d, // GL_TEXTURE_BINDING_2D_ARRAY
    0x8c29, // GL_MAX_GEOMETRY_TEXTURE_IMAGE_UNITS
    0x8c2a, // GL_TEXTURE_BUFFER_BINDING
    0x8c2b, // GL_MAX_TEXTURE_BUFFER_SIZE
    0x8c2c, // GL_TEXTURE_BINDING_BUFFER
    0x8c2d, // GL_TEXTURE_BUFFER_DATA_STORE_BINDING
    0x8c36, // GL_SAMPLE_SHADING
    0x8c37, // GL_MIN_SAMPLE_SHADING_VALUE
    0x8c80, // GL_MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS
    0x8c84, // GL_TRANSFORM_FEEDBACK_BUFFER_START
    0x8c85, // GL_TRANSFORM_FEEDBACK_BUFFER_SIZE
    0x8c89, // GL_RASTERIZER_DISCARD
    0x8c8a, // GL_MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS
    0x8c8b, // GL_MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS
    0x8c8f, // GL_TRANSFORM_FEEDBACK_BUFFER_BINDING
    0x8ca3, // GL_STENCIL_BACK_REF
    0x8ca4, // GL_STENCIL_BACK_VALUE_MASK
    0x8ca5, // GL_STENCIL_BACK_WRITEMASK
    0x8ca6, // GL_DRAW_FRAMEBUFFER_BINDING
    0x8ca7, // GL_RENDERBUFFER_BINDING
    0x8caa, // GL_READ_FRAMEBUFFER_BINDING
    0x8cdf, // GL_MAX_COLOR_ATTACHMENTS
    0x8d57, // GL_MAX_SAMPLES
    0x8d67, // GL_TEXTURE_BINDING_EXTERNAL_OES
    0x8d69, // GL_PRIMITIVE_RESTART_FIXED_INDEX
    0x8d6b, // GL_MAX_ELEMENT_INDEX
    0x8ddf, // GL_MAX_GEOMETRY_UNIFORM_COMPONENTS
    0x8de0, // GL_MAX_GEOMETRY_OUTPUT_VERTICES
    0x8de1, // GL_MAX_GEOMETRY_TOTAL_OUTPUT_COMPONENTS
    0x8df9, // GL_NUM_SHADER_BINARY_FORMATS
    0x8dfa, // GL_SHADER_COMPILER
    0x8dfb, // GL_MAX_VERTEX_UNIFORM_VECTORS
    0x8dfc, // GL_MAX_VARYING_VECTORS
    0x8dfd, // GL_MAX_FRAGMENT_UNIFORM_VECTORS
    0x8e1e, // GL_MAX_COMBINED_TESS_CONTROL_UNIFORM_COMPONENTS
    0x8e1f, // GL_MAX_COMBINED_TESS_EVALUATION_UNIFORM_COMPONENTS
    0x8e23, // GL_TRANSFORM_FEEDBACK_PAUSED
    0x8e24, // GL_TRANSFORM_FEEDBACK_ACTIVE
    0x8e25, // GL_TRANSFORM_FEEDBACK_BINDING
    0x8e28, // GL_TIMESTAMP
    0x8e4f, // GL_PROVOKING_VERTEX
    0x8e51, // GL_SAMPLE_MASK
    0x8e52, // GL_SAMPLE_MASK_VALUE
    0x8e59, // GL_MAX_SAMPLE_MASK_WORDS
    0x8e5a, // GL_MAX_GEOMETRY_SHADER_INVOCATIONS
    0x8e5b, // GL_MIN_FRAGMENT_INTERPOLATION_OFFSET
    0x8e5c, // GL_MAX_FRAGMENT_INTERPOLATION_OFFSET
    0x8e5e, // GL_MIN_PROGRAM_TEXTURE_GATHER_OFFSET
    0x8e5f, // GL_MAX_PROGRAM_TEXTURE_GATHER_OFFSET
    0x8e72, // GL_PATCH_VERTICES
    0x8e76, // GL_TESS_GEN_MODE
    0x8e7d, // GL_MAX_PATCH_VERTICES
    0x8e7e, // GL_MAX_TESS_GEN_LEVEL
    0x8e7f, // GL_MAX_TESS_CONTROL_UNIFORM_COMPONENTS
    0x8e80, // GL_MAX_TESS_EVALUATION_UNIFORM_COMPONENTS
    0x8e81, // GL_MAX_TESS_CONTROL_TEXTURE_IMAGE_UNITS
    0x8e82, // GL_MAX_TESS_EVALUATION_TEXTURE_IMAGE_UNITS
    0x8e83, // GL_MAX_TESS_CONTROL_OUTPUT_COMPONENTS
    0x8e84, // GL_MAX_TESS_PATCH_COMPONENTS
    0x8e85, // GL_MAX_TESS_CONTROL_TOTAL_OUTPUT_COMPONENTS
    0x8e86, // GL_MAX_TESS_EVALUATION_OUTPUT_COMPONENTS
    0x8e89, // GL_MAX_TESS_CONTROL_UNIFORM_BLOCKS
    0x8e8a, // GL_MAX_TESS_EVALUATION_UNIFORM_BLOCKS
    0x8f36, // GL_COPY_READ_BUFFER_BINDING
    0x8f37, // GL_COPY_WRITE_BUFFER_BINDING
    0x8f38, // GL_MAX_IMAGE_UNITS
    0x8f39, // GL_MAX_COMBINED_SHADER_OUTPUT_RESOURCES
    0x8f3a, // GL_IMAGE_BINDING_NAME
    0x8f3b, // GL_IMAGE_BINDING_LEVEL
    0x8f3c, // GL_IMAGE_BINDING_LAYERED
    0x8f3d, // GL_IMAGE_BINDING_LAYER
    0x8f3e, // GL_IMAGE_BINDING_ACCESS
    0x8f43, // GL_DRAW_INDIRECT_BUFFER_BINDING
    0x8f4f, // GL_VERTEX_BINDING_BUFFER
    0x8fbb, // GL_GPU_DISJOINT_EXT
    0x900a, // GL_TEXTURE_BINDING_CUBE_MAP_ARRAY
    0x906e, // GL_IMAGE_BINDING_FORMAT
    0x90bc, // GL_MIN_MAP_BUFFER_ALIGNMENT
    0x90ca, // GL_MAX_VERTEX_IMAGE_UNIFORMS
    0x90cb, // GL_MAX_TESS_CONTROL_IMAGE_UNIFORMS
    0x90cc, // GL_MAX_TESS_EVALUATION_IMAGE_UNIFORMS
    0x90cd, // GL_MAX_GEOMETRY_IMAGE_UNIFORMS
    0x90ce, // GL_MAX_FRAGMENT_IMAGE_UNIFORMS
    0x90cf, // GL_MAX_COMBINED_IMAGE_UNIFORMS
    0x90d3, // GL_SHADER_STORAGE_BUFFER_BINDING
    0x90d4, // GL_SHADER_STORAGE_BUFFER_START
    0x90d5, // GL_SHADER_STORAGE_BUFFER_SIZE
    0x90d6, // GL_MAX_VERTEX_SHADER_STORAGE_BLOCKS
    0x90d7, // GL_MAX_GEOMETRY_SHADER_STORAGE_BLOCKS
    0x90d8, // GL_MAX_TESS_CONTROL_SHADER_STORAGE_BLOCKS
    0x90d9, // GL_MAX_TESS_EVALUATION_SHADER_STORAGE_BLOCKS
    0x90da, // GL_MAX_FRAGMENT_SHADER_STORAGE_BLOCKS
    0x90db, // GL_MAX_COMPUTE_SHADER_STORAGE_BLOCKS
    0x90dc, // GL_MAX_COMBINED_SHADER_STORAGE_BLOCKS
    0x90dd, // GL_MAX_SHADER_STORAGE_BUFFER_BINDINGS
    0x90de, // GL_MAX_SHADER_STORAGE_BLOCK_SIZE
    0x90df, // GL_SHADER_STORAGE_BUFFER_OFFSET_ALIGNMENT
    0x90eb, // GL_MAX_COMPUTE_WORK_GROUP_INVOCATIONS
    0x90ef, // GL_DISPATCH_INDIRECT_BUFFER_BINDING
    0x90f3, // GL_CONTEXT_ROBUST_ACCESS
    0x9104, // GL_TEXTURE_BINDING_2D_MULTISAMPLE
    0x9105, // GL_TEXTURE_BINDING_2D_MULTISAMPLE_ARRAY
    0x910e, // GL_MAX_COLOR_TEXTURE_SAMPLES
    0x910f, // GL_MAX_DEPTH_TEXTURE_SAMPLES
    0x9110, // GL_MAX_INTEGER_SAMPLES
    0x9111, // GL_MAX_SERVER_WAIT_TIMEOUT
    0x9122, // GL_MAX_VERTEX_OUTPUT_COMPONENTS
    0x9123, // GL_MAX_GEOMETRY_INPUT_COMPONENTS
    0x9124, // GL_MAX_GEOMETRY_OUTPUT_COMPONENTS
    0x9125, // GL_MAX_FRAGMENT_INPUT_COMPONENTS
    0x9135, // GL_MAX_SAMPLES_IMG
    0x9143, // GL_MAX_DEBUG_MESSAGE_LENGTH
    0x9144, // GL_MAX_DEBUG_LOGGED_MESSAGES
    0x9145, // GL_DEBUG_LOGGED_MESSAGES
    0x919f, // GL_TEXTURE_BUFFER_OFFSET_ALIGNMENT
    0x91bb, // GL_MAX_COMPUTE_UNIFORM_BLOCKS
    0x91bc, // GL_MAX_COMPUTE_TEXTURE_IMAGE_UNITS
    0x91bd, // GL_MAX_COMPUTE_IMAGE_UNIFORMS
    0x91be, // GL_MAX_COMPUTE_WORK_GROUP_COUNT
    0x91bf, // GL_MAX_COMPUTE_WORK_GROUP_SIZE
    0x92c1, // GL_ATOMIC_COUNTER_BUFFER_BINDING
    0x92c2, // GL_ATOMIC_COUNTER_BUFFER_START
    0x92c3, // GL_ATOMIC_COUNTER_BUFFER_SIZE
    0x92cc, // GL_MAX_VERTEX_ATOMIC_COUNTER_BUFFERS
    0x92cd, // GL_MAX_TESS_CONTROL_ATOMIC_COUNTER_BUFFERS
    0x92ce, // GL_MAX_TESS_EVALUATION_ATOMIC_COUNTER_BUFFERS
    0x92cf, // GL_MAX_GEOMETRY_ATOMIC_COUNTER_BUFFERS
    0x92d0, // GL_MAX_FRAGMENT_ATOMIC_COUNTER_BUFFERS
    0x92d1, // GL_MAX_COMBINED_ATOMIC_COUNTER_BUFFERS
    0x92d2, // GL_MAX_VERTEX_ATOMIC_COUNTERS
    0x92d3, // GL_MAX_TESS_CONTROL_ATOMIC_COUNTERS
    0x92d4, // GL_MAX_TESS_EVALUATION_ATOMIC_COUNTERS
    0x92d5, // GL_MAX_GEOMETRY_ATOMIC_COUNTERS
    0x92d6, // GL_MAX_FRAGMENT_ATOMIC_COUNTERS
    0x92d7, // GL_MAX_COMBINED_ATOMIC_COUNTERS
    0x92d8, // GL_MAX_ATOMIC_COUNTER_BUFFER_SIZE
    0x92dc, // GL_MAX_ATOMIC_COUNTER_BUFFER_BINDINGS
    0x92e0, // GL_DEBUG_OUTPUT
    0x92f6, // GL_MAX_NAME_LENGTH
    0x92f7, // GL_MAX_NUM_ACTIVE_VARIABLES
    0x9302, // GL_BUFFER_BINDING
    0x9304, // GL_NUM_ACTIVE_VARIABLES
    0x9315, // GL_MAX_FRAMEBUFFER_WIDTH
    0x9316, // GL_MAX_FRAMEBUFFER_HEIGHT
    0x9317, // GL_MAX_FRAMEBUFFER_LAYERS
    0x9318, // GL_MAX_FRAMEBUFFER_SAMPLES
    0x935c, // GL_CLIP_ORIGIN
    0x935d, // GL_CLIP_DEPTH_MODE
    0x9380, // GL_NUM_SAMPLE_COUNTS
    0x93a4, // GL_PACK_REVERSE_ROW_ORDER_ANGLE
];
type Driver = unsafe extern "C" fn(*mut c_void, u32, u32, u32, *mut c_void, usize) -> u32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
struct Call {
    ctx: *mut c_void,
    kind: u32,
    pname: u32,
    index: u32,
    guest: u64,
    driver: Driver,
    write: Write,
}
impl Call {
    fn count(&self) -> Result<usize, u32> {
        match shape(self.pname).ok_or(INVALID_ENUM)? {
            Shape::Fixed(n) => Ok(n),
            Shape::Count(pname) => {
                if self.kind >= 4 {
                    return Err(INVALID_ENUM);
                }
                let mut n = [0i32; 16];
                let r =
                    unsafe { (self.driver)(self.ctx, 2, pname, 0, n.as_mut_ptr().cast(), n.len()) };
                if r != 0 {
                    return Err(r);
                }
                usize::try_from(n[0])
                    .ok()
                    .filter(|n| *n <= MAX_VECTOR)
                    .ok_or(INVALID_VALUE)
            }
        }
    }
    fn write(&self, ptr: *const c_void, bytes: usize) -> u32 {
        if bytes == 0 {
            return 0;
        }
        if self.guest == 0 || self.guest.checked_add((bytes - 1) as u64).is_none() {
            return BAD_MEMORY;
        }
        if unsafe { (self.write)(self.ctx, self.guest, ptr, bytes) } == 0 {
            BAD_MEMORY
        } else {
            0
        }
    }
    fn get<T: Default + Copy>(&self, count: usize, little_endian: impl Fn(T) -> T) -> u32 {
        // Keep a small typed stack buffer for normal fixed queries; reserve
        // exactly the driver-counted capacity for lists. No blind scalar
        // pointer or oversized copy into a guest output.
        let mut local = [T::default(); 16];
        let mut storage = Vec::new();
        let values = if count <= 16 {
            &mut local[..]
        } else {
            if storage.try_reserve_exact(count).is_err() {
                return OOM;
            }
            storage.resize(count, T::default());
            &mut storage[..]
        };
        let error = unsafe {
            (self.driver)(
                self.ctx,
                self.kind,
                self.pname,
                self.index,
                values.as_mut_ptr().cast(),
                values.len(),
            )
        };
        if error != 0 {
            return error;
        }
        let actual = &mut values[..count];
        for v in actual.iter_mut() {
            *v = little_endian(*v);
        }
        self.write(actual.as_ptr().cast(), std::mem::size_of_val(actual))
    }
}
/// # Safety
/// Driver callback must write the correctly typed GLES result within
/// supplied capacity. Write callback must access only the given bytes.
/// All callback pointers/context remain valid until return; no retention.
#[no_mangle]
pub unsafe extern "C" fn armr_state_query_v1(
    kind: u32,
    pname: u32,
    index: u32,
    guest: u64,
    ctx: *mut c_void,
    query: Option<Driver>,
    write: Option<Write>,
) -> u32 {
    let (Some(driver), Some(write)) = (query, write) else {
        return BAD_MEMORY;
    };
    if ctx.is_null() {
        return BAD_MEMORY;
    }
    let c = Call {
        ctx,
        kind,
        pname,
        index,
        guest,
        driver,
        write,
    };
    // Preserve documented GLES1 compatibility probes, not driver bugs.
    // Only the old integer-query route historically exported these values.
    if kind == 2 {
        let value = match pname {
            0x84e2 => Some(1i32), // MAX_TEXTURE_UNITS
            0x0d31 | 0x0d36 | 0x0d38 | 0x0d39 | 0x8842 | 0x86a4 => Some(0),
            // MAX_CLIP_PLANES aliases MAX_CLIP_DISTANCES in some GLES
            // extension contexts. Keep a real supported driver value.
            0x0d32 => {
                let mut v = [0i32; 16];
                let e =
                    unsafe { (driver)(ctx, kind, pname, index, v.as_mut_ptr().cast(), v.len()) };
                if e != 0 && e != INVALID_ENUM {
                    return e;
                }
                Some(if e == INVALID_ENUM { 0 } else { v[0] })
            }
            _ => None,
        };
        if let Some(n) = value {
            return c.write(n.to_le_bytes().as_ptr().cast(), 4);
        }
    }
    let count = match c.count() {
        Ok(n) => n,
        Err(e) => return e,
    };
    match kind {
        0 | 6 => c.get(count, |v: u8| v),
        1 => c.get(count, |v: f32| f32::from_bits(v.to_bits().to_le())),
        2 | 4 => c.get(count, i32::to_le),
        3 | 5 => c.get(count, i64::to_le),
        _ => INVALID_ENUM,
    }
}

/// Query a vertex attribute. GL_CURRENT_VERTEX_ATTRIB returns four
/// components; the array metadata selectors each return one. Vertex
/// pointer storage is a separate guest-address problem, not a driver pointer.
///
/// # Safety
/// Same synchronous, typed callback contract as armr_state_query_v1.
#[no_mangle]
pub unsafe extern "C" fn armr_attrib_query_v1(
    kind: u32,
    pname: u32,
    index: u32,
    guest: u64,
    ctx: *mut c_void,
    query: Option<Driver>,
    write: Option<Write>,
) -> u32 {
    let (Some(driver), Some(write)) = (query, write) else {
        return BAD_MEMORY;
    };
    if ctx.is_null() {
        return BAD_MEMORY;
    }
    let count = match pname {
        0x8626 => 4, // CURRENT_VERTEX_ATTRIB
        0x8622..=0x8625 | 0x886a | 0x889f | 0x88fd | 0x88fe | 0x82d4 | 0x82d5 => 1,
        _ => return INVALID_ENUM,
    };
    let c = Call {
        ctx,
        kind,
        pname,
        index,
        guest,
        driver,
        write,
    };
    match kind {
        0 => c.get(count, |v: f32| f32::from_bits(v.to_bits().to_le())),
        1 | 2 => c.get(count, i32::to_le),
        3 => c.get(count, u32::to_le),
        _ => INVALID_ENUM,
    }
}

/// Vertex state is scoped to a real context by the host. Attribute formats
/// and pointers belong to the VAO holding them, not to an attribute globally.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ArmrVertexAttrib {
    size: i32,
    ty: u32,
    normalized: u32,
    stride: i32,
    pointer: u64,
    buffer_offset: u32,
    integer_attrib: u32,
}

pub struct ArmrVertexTable(
    std::collections::BTreeMap<u32, std::collections::BTreeMap<u32, ArmrVertexAttrib>>,
);

#[no_mangle]
pub extern "C" fn armr_vertex_table_new_v1() -> *mut ArmrVertexTable {
    Box::into_raw(Box::new(ArmrVertexTable(Default::default())))
}

/// # Safety
/// Null or a table returned by new; never drop twice or during access.
#[no_mangle]
pub unsafe extern "C" fn armr_vertex_table_drop_v1(table: *mut ArmrVertexTable) {
    if !table.is_null() {
        drop(unsafe { Box::from_raw(table) });
    }
}

/// # Safety
/// table is exclusively borrowed by the currently bound EGL context.
#[no_mangle]
pub unsafe extern "C" fn armr_vertex_table_set_v1(
    table: *mut ArmrVertexTable,
    vao: u32,
    index: u32,
    value: ArmrVertexAttrib,
) {
    if let Some(t) = unsafe { table.as_mut() } {
        t.0.entry(vao).or_default().insert(index, value);
    }
}

/// # Safety
/// table is borrowed for the call; out points to distinct writable storage.
#[no_mangle]
pub unsafe extern "C" fn armr_vertex_table_get_v1(
    table: *const ArmrVertexTable,
    vao: u32,
    index: u32,
    out: *mut ArmrVertexAttrib,
) -> i32 {
    let Some(t) = (unsafe { table.as_ref() }) else {
        return 0;
    };
    let Some(value) = t.0.get(&vao).and_then(|v| v.get(&index)) else {
        return 0;
    };
    if out.is_null() {
        return 0;
    }
    unsafe {
        out.write(*value);
    }
    1
}

/// # Safety
/// table is borrowed for this call by its current EGL context.
#[no_mangle]
pub unsafe extern "C" fn armr_vertex_table_count_v1(
    table: *const ArmrVertexTable,
    vao: u32,
) -> usize {
    unsafe { table.as_ref() }
        .and_then(|t| t.0.get(&vao))
        .map_or(0, |v| v.len())
}

/// # Safety
/// table is exclusively borrowed by the currently bound EGL context.
#[no_mangle]
pub unsafe extern "C" fn armr_vertex_table_delete_vao_v1(table: *mut ArmrVertexTable, vao: u32) {
    if vao != 0 {
        if let Some(t) = unsafe { table.as_mut() } {
            t.0.remove(&vao);
        }
    }
}

/// # Safety
/// table is borrowed for the call; returns the next client-backed slot at or
/// after from, or u32::MAX. A VAO index has already passed driver validation.
#[no_mangle]
pub unsafe extern "C" fn armr_vertex_table_next_client_v1(
    table: *const ArmrVertexTable,
    vao: u32,
    from: u32,
) -> u32 {
    unsafe { table.as_ref() }
        .and_then(|t| t.0.get(&vao))
        .and_then(|attrs| attrs.range(from..).find(|(_, a)| a.buffer_offset == 0))
        .map_or(u32::MAX, |(&i, _)| i)
}

/// Decode guest GLES indices as little endian and plan the maximum element
/// fetched. Markers are skipped *before* adding base vertex. A negative or
/// oversized resulting vertex must never become a native staging offset.
/// # Safety
/// data is readable for len bytes and max_vertex points to a distinct u32.
/// Returns -1 for an unsupported range, 0 for no vertices, 1 for a usable bound.
#[no_mangle]
pub unsafe extern "C" fn armr_client_index_bound_v1(
    ty: u32,
    data: *const u8,
    len: usize,
    base: i32,
    restart: u32,
    max_vertex: *mut u32,
) -> i32 {
    let (width, marker) = match ty {
        0x1401 => (1, u8::MAX as u32),
        0x1403 => (2, u16::MAX as u32),
        0x1405 => (4, u32::MAX),
        _ => return -1,
    };
    if max_vertex.is_null() || len > (64 << 20) || len % width != 0 || (data.is_null() && len != 0)
    {
        return -1;
    }
    unsafe { max_vertex.write(0) };
    if len == 0 {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    let mut high = None;
    for chunk in bytes.chunks_exact(width) {
        let index = match width {
            1 => u32::from(chunk[0]),
            2 => u32::from(u16::from_le_bytes([chunk[0], chunk[1]])),
            _ => u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]),
        };
        if restart != 0 && index == marker {
            continue;
        }
        let Some(adjusted) = index.checked_add_signed(base) else {
            return -1;
        };
        high = Some(high.unwrap_or(0).max(adjusted));
    }
    if let Some(n) = high {
        unsafe { max_vertex.write(n) };
        1
    } else {
        0
    }
}

/// Shared shader/program tracking only records ownership and deletion requests.
/// Native GL decides when an executable is no longer current in any context
/// and when the last program detaches a shader. No guessed attachment graph.
#[derive(Default)]
pub struct ArmrShaderObjects([std::collections::BTreeMap<u32, bool>; 2]);

#[no_mangle]
pub extern "C" fn armr_shader_objects_new_v1() -> *mut ArmrShaderObjects {
    Box::into_raw(Box::new(ArmrShaderObjects::default()))
}

/// # Safety
/// Null or a live table created by new; no concurrent access.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_objects_drop_v1(table: *mut ArmrShaderObjects) {
    if !table.is_null() {
        drop(unsafe { Box::from_raw(table) });
    }
}

/// # Safety
/// Table is exclusively borrowed. name is an actual newly created native
/// object, not a guest-selected number. The driver may reuse a previous
/// deletion-requested name after completing deferred destruction.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_objects_register_v1(
    table: *mut ArmrShaderObjects,
    kind: u32,
    name: u32,
) -> i32 {
    let Some(objects) = (unsafe { table.as_mut() }).and_then(|t| t.0.get_mut(kind as usize)) else {
        return 0;
    };
    if name == 0 || objects.get(&name) == Some(&false) {
        return 0;
    }
    objects.insert(name, false);
    1
}

/// # Safety
/// Null or a live borrowed table synchronized by the native lock.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_objects_state_v1(
    table: *const ArmrShaderObjects,
    kind: u32,
    name: u32,
) -> u32 {
    (unsafe { table.as_ref() })
        .and_then(|t| t.0.get(kind as usize))
        .and_then(|objects| objects.get(&name))
        .map_or(0, |&pending| if pending { 2 } else { 1 })
}

/// # Safety
/// Table is exclusively borrowed after the driver accepted deletion.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_objects_pending_v1(
    table: *mut ArmrShaderObjects,
    kind: u32,
    name: u32,
) {
    if let Some(pending) = (unsafe { table.as_mut() })
        .and_then(|t| t.0.get_mut(kind as usize))
        .and_then(|objects| objects.get_mut(&name))
    {
        *pending = true;
    }
}

/// # Safety
/// Table is exclusively borrowed; driver confirmed this object no longer exists.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_objects_remove_v1(
    table: *mut ArmrShaderObjects,
    kind: u32,
    name: u32,
) {
    if let Some(objects) = (unsafe { table.as_mut() }).and_then(|t| t.0.get_mut(kind as usize)) {
        objects.remove(&name);
    }
}

/// # Safety
/// Table is exclusively borrowed, during native share-group teardown.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_objects_forget_v1(table: *mut ArmrShaderObjects, kind: u32) {
    if let Some(objects) = (unsafe { table.as_mut() }).and_then(|t| t.0.get_mut(kind as usize)) {
        objects.clear();
    }
}

/// # Safety
/// Null or a live synchronized borrowed table.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_objects_count_v1(
    table: *const ArmrShaderObjects,
    kind: u32,
    pending_only: i32,
) -> usize {
    (unsafe { table.as_ref() })
        .and_then(|t| t.0.get(kind as usize))
        .map_or(0, |objects| {
            if pending_only == 0 {
                objects.len()
            } else {
                objects.values().filter(|&&p| p).count()
            }
        })
}

/// # Safety
/// Table is borrowed under the lock, output holds capacity writable u32s.
#[no_mangle]
pub unsafe extern "C" fn armr_shader_objects_copy_v1(
    table: *const ArmrShaderObjects,
    kind: u32,
    pending_only: i32,
    out: *mut u32,
    capacity: usize,
) -> usize {
    if out.is_null() {
        return 0;
    }
    let Some(objects) = (unsafe { table.as_ref() }).and_then(|t| t.0.get(kind as usize)) else {
        return 0;
    };
    let mut count = 0;
    for (&name, _) in objects
        .iter()
        .filter(|(_, p)| pending_only == 0 || **p)
        .take(capacity)
    {
        unsafe { out.add(count).write(name) };
        count += 1;
    }
    count
}

/// Framebuffers are context-local containers. Renderbuffers are shared
/// resources and use scope zero; positive scope tokens represent actual EGL
/// context identities, never a guest-provided name.
pub struct ArmrRenderNames(std::collections::BTreeMap<u64, std::collections::BTreeSet<u32>>);

#[no_mangle]
pub extern "C" fn armr_render_names_new_v1() -> *mut ArmrRenderNames {
    Box::into_raw(Box::new(ArmrRenderNames(Default::default())))
}

/// # Safety
/// A live table returned by new, or null. No other readers remain.
#[no_mangle]
pub unsafe extern "C" fn armr_render_names_drop_v1(table: *mut ArmrRenderNames) {
    if !table.is_null() {
        drop(unsafe { Box::from_raw(table) });
    }
}

/// # Safety
/// Null or an exclusively borrowed table; names points to count readable u32s.
#[no_mangle]
pub unsafe extern "C" fn armr_render_names_register_v1(
    table: *mut ArmrRenderNames,
    scope: u64,
    names: *const u32,
    count: usize,
) -> i32 {
    let Some(t) = (unsafe { table.as_mut() }) else {
        return 0;
    };
    if count == 0 {
        return 1;
    }
    if names.is_null() || count > 4096 {
        return 0;
    }
    let names = unsafe { std::slice::from_raw_parts(names, count) };
    let verified: std::collections::BTreeSet<_> = names.iter().copied().collect();
    if verified.len() != count
        || verified.contains(&0)
        || t.0
            .get(&scope)
            .is_some_and(|current| !current.is_disjoint(&verified))
    {
        return 0;
    }
    t.0.entry(scope).or_default().extend(verified);
    1
}

/// # Safety
/// Null or a live borrowed table, synchronized by the native lock.
#[no_mangle]
pub unsafe extern "C" fn armr_render_names_has_v1(
    table: *const ArmrRenderNames,
    scope: u64,
    name: u32,
) -> i32 {
    i32::from(
        unsafe { table.as_ref() }
            .and_then(|t| t.0.get(&scope))
            .is_some_and(|names| names.contains(&name)),
    )
}

/// # Safety
/// Null or an exclusively borrowed table.
#[no_mangle]
pub unsafe extern "C" fn armr_render_names_remove_v1(
    table: *mut ArmrRenderNames,
    scope: u64,
    name: u32,
) {
    if let Some(t) = unsafe { table.as_mut() } {
        if let Some(names) = t.0.get_mut(&scope) {
            names.remove(&name);
        }
        if t.0.get(&scope).is_some_and(|names| names.is_empty()) {
            t.0.remove(&scope);
        }
    }
}

/// # Safety
/// Null or an exclusively borrowed table. The corresponding native context
/// has been destroyed or its resource names have been released.
#[no_mangle]
pub unsafe extern "C" fn armr_render_names_forget_v1(table: *mut ArmrRenderNames, scope: u64) {
    if let Some(t) = unsafe { table.as_mut() } {
        t.0.remove(&scope);
    }
}

/// # Safety
/// Null or a live table synchronized by the native lock.
#[no_mangle]
pub unsafe extern "C" fn armr_render_names_count_v1(
    table: *const ArmrRenderNames,
    scope: u64,
) -> usize {
    unsafe { table.as_ref() }
        .and_then(|t| t.0.get(&scope))
        .map_or(0, |n| n.len())
}

/// # Safety
/// Null or a live table synchronized by the native lock; out is writable
/// for capacity names. The result is the exact copied count.
#[no_mangle]
pub unsafe extern "C" fn armr_render_names_copy_v1(
    table: *const ArmrRenderNames,
    scope: u64,
    out: *mut u32,
    capacity: usize,
) -> usize {
    if out.is_null() {
        return 0;
    }
    let Some(names) = (unsafe { table.as_ref() }).and_then(|t| t.0.get(&scope)) else {
        return 0;
    };
    let count = names.len().min(capacity);
    for (i, name) in names.iter().take(count).enumerate() {
        unsafe {
            out.add(i).write(*name);
        }
    }
    count
}

/// GL_FRAMEBUFFER is the DRAW binding for attachment/status operations.
/// An actual driver without separate READ support must reject that target.
#[no_mangle]
pub extern "C" fn armr_framebuffer_binding_pname_v1(target: u32) -> u32 {
    match target {
        0x8d40 | 0x8ca9 => 0x8ca6,
        0x8ca8 => 0x8caa,
        _ => 0,
    }
}

/// A texture sub-image must first use the real driver. This table only
/// determines whether a compatibility retry could define missing storage
/// without destroying a previously accepted definition. A generated mip chain
/// may have implementation-dependent bounds; conservatively protect all of it.
#[derive(Default)]
pub struct ArmrTextureLevels {
    levels: std::collections::BTreeMap<(u32, u32, i32), (i32, i32)>,
    generated: std::collections::BTreeSet<(u32, u32)>,
}

fn texture_binding_target(target: u32) -> u32 {
    if (0x8515..=0x851a).contains(&target) {
        0x8513
    } else {
        target
    }
}

/// Use the native context's actual active unit and binding, not a global
/// shadow that might describe a different EGL render thread.
#[no_mangle]
pub extern "C" fn armr_texture_binding_pname_v1(target: u32) -> u32 {
    match texture_binding_target(target) {
        0x0de1 => 0x8069,
        0x8513 => 0x8514,
        0x806f => 0x806a,
        0x8c1a => 0x8c1d,
        0x8d65 => 0x8d67,
        0x9100 => 0x9104,
        0x9102 => 0x9105,
        0x8c2a => 0x8c2c,
        0x9009 => 0x900a,
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn armr_texture_levels_new_v1() -> *mut ArmrTextureLevels {
    Box::into_raw(Box::new(ArmrTextureLevels::default()))
}

/// # Safety
/// Null or a live table, exclusively owned by the calling renderer.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_levels_drop_v1(table: *mut ArmrTextureLevels) {
    if !table.is_null() {
        drop(unsafe { Box::from_raw(table) });
    }
}

/// # Safety
/// Null or a live table, synchronized by the native texture lock.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_levels_forget_v1(
    table: *mut ArmrTextureLevels,
    texture: u32,
) {
    if let Some(t) = unsafe { table.as_mut() } {
        t.levels.retain(|&(tex, _, _), _| tex != texture);
        t.generated.retain(|&(tex, _)| tex != texture);
    }
}

/// # Safety
/// Null or a live exclusively borrowed texture table. Driver has validated the
/// image definition. Texture zero is not tracked for compatibility retries.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_levels_define_v1(
    table: *mut ArmrTextureLevels,
    texture: u32,
    target: u32,
    level: i32,
    width: i32,
    height: i32,
) {
    if texture != 0 && level >= 0 && width >= 0 && height >= 0 {
        if let Some(t) = unsafe { table.as_mut() } {
            t.levels.insert((texture, target, level), (width, height));
        }
    }
}

/// # Safety
/// Null or an exclusively borrowed texture table, after successful mipmap generation.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_levels_generated_v1(
    table: *mut ArmrTextureLevels,
    texture: u32,
    target: u32,
) {
    if texture != 0 {
        if let Some(t) = unsafe { table.as_mut() } {
            t.generated
                .insert((texture, texture_binding_target(target)));
        }
    }
}

/// # Safety
/// Null or a live borrowed texture table synchronized by the native lock.
/// True means only that no previous supported definition was observed.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_levels_may_define_v1(
    table: *const ArmrTextureLevels,
    texture: u32,
    target: u32,
    level: i32,
) -> i32 {
    let valid =
        texture != 0 && level >= 0 && (target == 0x0de1 || (0x8515..=0x851a).contains(&target));
    i32::from(
        valid
            && unsafe { table.as_ref() }.is_some_and(|t| {
                !t.levels.contains_key(&(texture, target, level))
                    && !t
                        .generated
                        .contains(&(texture, texture_binding_target(target)))
            }),
    )
}

/// # Safety
/// Null or a live borrowed texture table synchronized by the native lock.
#[no_mangle]
pub unsafe extern "C" fn armr_texture_levels_count_v1(
    table: *const ArmrTextureLevels,
    texture: u32,
) -> usize {
    unsafe { table.as_ref() }.map_or(0, |t| {
        t.levels
            .range((texture, 0, i32::MIN)..=(texture, u32::MAX, i32::MAX))
            .filter(|(_, &(w, h))| w > 0 && h > 0)
            .count()
    })
}

/// Guest mapping leases for shared buffer objects. Native memory addresses
/// stay outside this table. Each retired object returns its allocation exactly
/// once so the host can release the guest heap block.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ArmrMappedBuffer {
    guest_address: u64,
    offset: u64,
    length: u64,
    access: u32,
    reserved: u32,
}

pub struct ArmrMappedBuffers(std::collections::BTreeMap<u32, ArmrMappedBuffer>);

#[no_mangle]
pub extern "C" fn armr_mapped_buffers_new_v1() -> *mut ArmrMappedBuffers {
    Box::into_raw(Box::new(ArmrMappedBuffers(Default::default())))
}

/// # Safety
/// Null or a live table created by new. The caller releases all leases first.
#[no_mangle]
pub unsafe extern "C" fn armr_mapped_buffers_drop_v1(table: *mut ArmrMappedBuffers) {
    if !table.is_null() {
        drop(unsafe { Box::from_raw(table) });
    }
}

/// # Safety
/// Null or a live table, synchronized by the native buffer-map lock.
#[no_mangle]
pub unsafe extern "C" fn armr_mapped_buffers_empty_v1(table: *const ArmrMappedBuffers) -> i32 {
    i32::from(unsafe { table.as_ref() }.is_none_or(|t| t.0.is_empty()))
}

/// # Safety
/// Table access is synchronized by the native lock. out is non-overlapping
/// writable storage when supplied; a null out performs an existence check.
#[no_mangle]
pub unsafe extern "C" fn armr_mapped_buffers_get_v1(
    table: *const ArmrMappedBuffers,
    buffer: u32,
    out: *mut ArmrMappedBuffer,
) -> i32 {
    let Some(record) = (unsafe { table.as_ref() }).and_then(|t| t.0.get(&buffer)) else {
        return 0;
    };
    if !out.is_null() {
        unsafe { out.write(*record) };
    }
    1
}

/// # Safety
/// The caller owns exclusive table access and the live guest allocation.
/// Returns 0 without replacing an existing lease.
#[no_mangle]
pub unsafe extern "C" fn armr_mapped_buffers_insert_v1(
    table: *mut ArmrMappedBuffers,
    buffer: u32,
    record: ArmrMappedBuffer,
) -> i32 {
    use std::collections::btree_map::Entry;
    let Some(t) = (unsafe { table.as_mut() }) else {
        return 0;
    };
    if buffer == 0
        || record.guest_address == 0
        || record.length == 0
        || record.offset.checked_add(record.length).is_none()
    {
        return 0;
    }
    match t.0.entry(buffer) {
        Entry::Vacant(slot) => {
            slot.insert(record);
            1
        }
        Entry::Occupied(_) => 0,
    }
}

/// # Safety
/// Null or an exclusively borrowed live table.
#[no_mangle]
pub unsafe extern "C" fn armr_mapped_buffers_remove_v1(
    table: *mut ArmrMappedBuffers,
    buffer: u32,
) -> u64 {
    unsafe { table.as_mut() }
        .and_then(|t| t.0.remove(&buffer))
        .map_or(0, |r| r.guest_address)
}

/// # Safety
/// Null or an exclusively borrowed live table. Returns the next allocation
/// to release during shutdown, or zero when empty.
#[no_mangle]
pub unsafe extern "C" fn armr_mapped_buffers_pop_v1(table: *mut ArmrMappedBuffers) -> u64 {
    unsafe { table.as_mut() }
        .and_then(|t| t.0.pop_first())
        .map_or(0, |(_, r)| r.guest_address)
}

/// GL_OES_mapbuffer's whole-store write-only access translates to the same
/// bounded driver mapping as ES3 GL_MAP_WRITE_BIT; invalid enums do not map.
#[no_mangle]
pub extern "C" fn armr_map_buffer_oes_access_v1(target: u32, access: u32) -> u32 {
    if matches!(target, 0x8892 | 0x8893) && access == 0x88b9 {
        0
    } else {
        INVALID_ENUM
    }
}

/// Core GLES3 mapping constraints. The backend remains authoritative for
/// immutable-storage access, current bindings and supported extensions.
#[no_mangle]
pub extern "C" fn armr_buffer_map_plan_v1(offset: u64, len: u64, capacity: u64, flags: u32) -> u32 {
    const INVALID_OPERATION: u32 = 0x0502;
    const READ: u32 = 1;
    const WRITE: u32 = 2;
    if flags & !0x3f != 0 || offset > capacity || len > capacity.saturating_sub(offset) {
        return INVALID_VALUE;
    }
    if len == 0
        || flags & (READ | WRITE) == 0
        || flags & READ != 0 && flags & (4 | 8 | 32) != 0
        || flags & 16 != 0 && flags & WRITE == 0
    {
        return INVALID_OPERATION;
    }
    if len > (64 << 20) {
        return OOM;
    }
    0
}

/// Bytes needed from one guest attribute. A nonzero divisor advances the
/// attribute per instance, not per vertex, even for a noninstanced draw
/// (one instance). The shared budget includes index and earlier attribute data.
#[no_mangle]
pub extern "C" fn armr_client_attrib_span_v1(
    size: i32,
    ty: u32,
    stride: i32,
    max_vertex: u32,
    instances: u32,
    divisor: u32,
    already_staged: usize,
) -> usize {
    const BUDGET: usize = 64 << 20;
    if !(1..=4).contains(&size) || stride < 0 || instances == 0 {
        return 0;
    }
    let elem = match ty {
        0x1400 | 0x1401 => size as usize, // BYTE, UNSIGNED_BYTE
        0x1402 | 0x1403 | 0x140b | 0x8d61 => size as usize * 2, // SHORT / HALF_FLOAT
        0x1404..=0x1406 | 0x140c => size as usize * 4, // INT, UNSIGNED_INT, FLOAT, FIXED
        0x8368 | 0x8d9f if size == 4 => 4, // packed 2_10_10_10_REV
        _ => return 0,
    };
    let stride = if stride == 0 { elem } else { stride as usize };
    let last = (instances - 1).checked_div(divisor).unwrap_or(max_vertex) as usize;
    last.checked_mul(stride)
        .and_then(|n| n.checked_add(elem))
        .filter(|&n| n <= BUDGET.saturating_sub(already_staged))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Rig {
        count: i32,
        error: u32,
        calls: u32,
        writes: u32,
        out: Vec<u8>,
    }
    unsafe extern "C" fn read(
        ctx: *mut c_void,
        kind: u32,
        pname: u32,
        _index: u32,
        ptr: *mut c_void,
        cap: usize,
    ) -> u32 {
        let r = unsafe { &mut *ctx.cast::<Rig>() };
        r.calls += 1;
        if pname == 0x86a2 {
            unsafe { ptr.cast::<i32>().write(r.count) };
            return 0;
        }
        if r.error != 0 {
            return r.error;
        }
        let n = if pname == 0x86a3 { r.count as usize } else { 4 };
        assert!(cap >= n);
        for i in 0..n {
            match kind {
                0 => unsafe { ptr.cast::<u8>().add(i).write((i % 2) as u8) },
                1 => unsafe { ptr.cast::<f32>().add(i).write(i as f32 + 0.25) },
                2 => unsafe { ptr.cast::<i32>().add(i).write(i as i32 + 100) },
                3 => unsafe { ptr.cast::<i64>().add(i).write(i as i64 + 0x100000000) },
                _ => unreachable!(),
            }
        }
        0
    }
    unsafe extern "C" fn write(
        ctx: *mut c_void,
        guest: u64,
        ptr: *const c_void,
        len: usize,
    ) -> i32 {
        let r = unsafe { &mut *ctx.cast::<Rig>() };
        r.writes += 1;
        let Some(dst) = r.out.get_mut(guest as usize..guest as usize + len) else {
            return 0;
        };
        dst.copy_from_slice(unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) });
        1
    }
    fn go(r: &mut Rig, kind: u32, pname: u32) -> u32 {
        unsafe {
            armr_state_query_v1(
                kind,
                pname,
                0,
                4,
                (r as *mut Rig).cast(),
                Some(read),
                Some(write),
            )
        }
    }
    #[test]
    fn variable_lists_and_fixed_values_copy_only_required_components() {
        let mut r = Rig {
            count: 20,
            out: vec![0xa5; 100],
            ..Rig::default()
        };
        assert_eq!(go(&mut r, 2, 0x86a3), 0);
        let mut expected = vec![0xa5; 100];
        for (i, dst) in expected[4..84].chunks_exact_mut(4).enumerate() {
            dst.copy_from_slice(&(100 + i as i32).to_le_bytes());
        }
        assert_eq!(r.out, expected);
        r.error = INVALID_ENUM;
        r.count = 4;
        assert_eq!(go(&mut r, 2, 0x86a3), INVALID_ENUM);
        assert_eq!(r.out, expected);
        let prev = r.calls;
        r.count = (MAX_VECTOR + 1) as i32;
        assert_eq!(go(&mut r, 0, 0x86a3), INVALID_VALUE);
        assert_eq!(r.calls, prev + 1);
        assert_eq!(r.out, expected);
        assert_eq!(go(&mut r, 1, 0xdeadbeef), INVALID_ENUM);
        assert_eq!(r.calls, prev + 1);
        r.count = 0;
        r.error = 0;
        assert_eq!(go(&mut r, 2, 0x86a3), 0);
        assert_eq!(r.out, expected);
        r.out.fill(0xa5);
        assert_eq!(go(&mut r, 0, 0x0ba2), 0);
        assert_eq!(
            &r.out[..10],
            &[0xa5, 0xa5, 0xa5, 0xa5, 0, 1, 0, 1, 0xa5, 0xa5]
        );
        // Old code mislabeled TEXTURE24 / CND_ATI as GLES1 capabilities.
        let before = r.calls;
        assert_eq!(go(&mut r, 2, 0x84d8), INVALID_ENUM);
        assert_eq!(r.calls, before);
        assert_eq!(go(&mut r, 2, 0x84e2), 0);
        assert_eq!(&r.out[4..8], &1i32.to_le_bytes());
        assert_eq!(go(&mut r, 2, 0x8842), 0);
        assert_eq!(&r.out[4..8], &0i32.to_le_bytes());
    }
    #[test]
    fn known_shapes_are_bounded_and_scalar_table_sorted() {
        assert!(SCALAR.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(shape(0x0ba2), Some(Shape::Fixed(4)));
        assert_eq!(shape(0x92be), Some(Shape::Fixed(8)));
        assert_eq!(shape(0x86a3), Some(Shape::Count(0x86a2)));
        assert_eq!(shape(0x8df8), Some(Shape::Count(0x8df9)));
        assert_eq!(shape(0x87ff), Some(Shape::Count(0x87fe)));
        assert_eq!(shape(0xdeadbeef), None);
    }
}
