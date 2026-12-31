//! Bounded GLES uniform reflection and readback. The driver owns actual
//! shader/link state; Rust owns guest output size, endian/layout, and
//! array/structured-name lookup without assuming contiguous locations.
use std::ffi::c_void;
const INVALID_ENUM: u32 = 0x0500;
const INVALID_VALUE: u32 = 0x0501;
const INVALID_OPERATION: u32 = 0x0502;
const OOM: u32 = 0x0505;
const BAD_MEMORY: u32 = u32::MAX;
const MAX_NAME: usize = 1024 * 1024;
// Bound repeated name lookups independently from single-name requests.
const MAX_REFLECT_NAME: usize = 4096;
const MAX_ENTRIES: i32 = 16384;
const MAX_LOCATIONS: usize = 65536;

#[repr(C)]
#[derive(Default)]
pub struct Meta {
    length: i32,
    count: i32,
    ty: u32,
}
type Driver =
    unsafe extern "C" fn(*mut c_void, u32, u32, u32, u32, *mut c_void, usize, *mut Meta) -> u32;
type Write = unsafe extern "C" fn(*mut c_void, u64, *const c_void, usize) -> i32;
#[derive(Clone, Copy, PartialEq)]
enum Active {
    Uniform,
    Block,
    Attribute,
}
impl Active {
    fn driver(self) -> u32 {
        match self {
            Self::Uniform => 1,
            Self::Block => 7,
            Self::Attribute => 8,
        }
    }
    fn longest(self) -> u32 {
        match self {
            Self::Uniform => 0x8b87,   // ACTIVE_UNIFORM_MAX_LENGTH
            Self::Block => 0x8a35,     // ACTIVE_UNIFORM_BLOCK_MAX_NAME_LENGTH
            Self::Attribute => 0x8b8a, // ACTIVE_ATTRIBUTE_MAX_LENGTH
        }
    }
}
struct Query {
    ctx: *mut c_void,
    driver: Driver,
    write: Write,
    program: u32,
}
impl Query {
    fn call<T>(&self, op: u32, a: u32, b: u32, data: &mut [T], meta: &mut Meta) -> Result<(), u32> {
        let result = unsafe {
            (self.driver)(
                self.ctx,
                op,
                self.program,
                a,
                b,
                data.as_mut_ptr().cast(),
                data.len(),
                meta,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(result)
        }
    }
    fn program_iv(&self, pname: u32) -> Result<i32, u32> {
        let mut out = [0i32; 1];
        self.call(0, pname, 0, &mut out, &mut Meta::default())?;
        Ok(out[0])
    }
    fn active(&self, index: u32, buf: &mut [u8], kind: Active) -> Result<Meta, u32> {
        let mut m = Meta::default();
        self.call(kind.driver(), index, 0, buf, &mut m)?;
        let len = usize::try_from(m.length).map_err(|_| INVALID_OPERATION)?;
        if (buf.is_empty() && len != 0)
            || (!buf.is_empty() && (len >= buf.len() || buf[len] != 0))
            || (kind != Active::Block && m.count <= 0)
        {
            return Err(INVALID_OPERATION);
        }
        Ok(m)
    }
    fn location(&self, name: &[u8], budget: &mut usize) -> Result<i32, u32> {
        *budget = budget.checked_sub(1).ok_or(INVALID_OPERATION)?;
        let mut n = name.to_vec();
        if n.last() != Some(&0) {
            n.push(0);
        }
        let mut m = Meta::default();
        self.call(2, 0, 0, &mut n, &mut m)?;
        Ok(m.count)
    }
    fn matches(
        &self,
        name: &[u8],
        count: i32,
        target: i32,
        budget: &mut usize,
    ) -> Result<bool, u32> {
        if self.location(name, budget)? == target {
            return Ok(true);
        }
        if count <= 1 {
            return Ok(false);
        }
        // A basic array can be reported with a trailing [0], and fields of
        // arrays of structures can embed an array subscript. Check actual
        // driver locations rather than guessing location arithmetic.
        let zeroes: Vec<_> = name
            .windows(3)
            .enumerate()
            .filter_map(|(i, s)| (s == b"[0]").then_some(i))
            .collect();
        for i in 1..count {
            let sub = format!("[{i}]");
            if zeroes.is_empty() {
                let mut trial = name.to_vec();
                trial.extend_from_slice(sub.as_bytes());
                if self.location(&trial, budget)? == target {
                    return Ok(true);
                }
            } else {
                for &at in &zeroes {
                    let mut trial = Vec::with_capacity(name.len() + sub.len() - 3);
                    trial.extend_from_slice(&name[..at]);
                    trial.extend_from_slice(sub.as_bytes());
                    trial.extend_from_slice(&name[at + 3..]);
                    if self.location(&trial, budget)? == target {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }
    // Resolve from the current linked program on every query. Caching
    // by program ID alone could return the wrong size after relink or reuse.
    fn width(&self, loc: i32) -> Result<usize, u32> {
        if self.program_iv(0x8b82)? == 0 || loc < 0 {
            return Err(INVALID_OPERATION);
        }
        let active = self.program_iv(0x8b86)?;
        let max = self.program_iv(0x8b87)?;
        if !(0..=MAX_ENTRIES).contains(&active) || max < 0 || max as usize > MAX_REFLECT_NAME {
            return Err(INVALID_OPERATION);
        }
        if active == 0 || max == 0 {
            return Err(INVALID_OPERATION);
        }
        let mut name = allocate::<u8>(max as usize)?;
        let mut budget = MAX_LOCATIONS;
        for idx in 0..active as u32 {
            let m = self.active(idx, &mut name, Active::Uniform)?;
            let actual = &name[..m.length as usize];
            if self.matches(actual, m.count, loc, &mut budget)? {
                return components(m.ty).ok_or(INVALID_OPERATION);
            }
        }
        Err(INVALID_OPERATION)
    }
    // Preflight all ranges before writing so an inaccessible final output
    // does not partially replace other caller data.
    fn publish(&self, fields: &[(u64, &[u8])]) -> Result<(), u32> {
        for &(addr, data) in fields {
            if addr == 0 || data.is_empty() {
                continue;
            }
            if addr.checked_add((data.len() - 1) as u64).is_none()
                || unsafe { (self.write)(self.ctx, addr, std::ptr::null(), data.len()) } == 0
            {
                return Err(BAD_MEMORY);
            }
        }
        for &(addr, data) in fields {
            if addr != 0
                && !data.is_empty()
                && unsafe { (self.write)(self.ctx, addr, data.as_ptr().cast(), data.len()) } == 0
            {
                return Err(BAD_MEMORY);
            }
        }
        Ok(())
    }
}
fn allocate<T: Default + Clone>(len: usize) -> Result<Vec<T>, u32> {
    let mut v = Vec::new();
    v.try_reserve_exact(len).map_err(|_| OOM)?;
    v.resize(len, T::default());
    Ok(v)
}
fn components(ty: u32) -> Option<usize> {
    Some(match ty{
        0x8b50|0x8b53|0x8b57|0x8dc6=>2,
        0x8b51|0x8b54|0x8b58|0x8dc7=>3,
        0x8b52|0x8b55|0x8b59|0x8dc8|0x8b5a=>4,
        0x8b5b=>9,0x8b5c=>16,
        0x8b65|0x8b67=>6,0x8b66|0x8b69=>8,0x8b68|0x8b6a=>12,
        0x1404|0x1405|0x1406|0x8b56|
        // Core GLES2/3.x samplers, images and atomic counters; one word
        // per uniform element. Include common Android external samplers.
        0x8b5e|0x8b5f|0x8b60|0x8b62|0x8dc1|0x8dc2|0x8dc4|0x8dc5|
        0x8dca..=0x8dcc|0x8dcf|0x8dd0|0x8dd2..=0x8dd4|0x8dd7|0x8dd8|
        0x900c..=0x900f|0x9108..=0x910d|0x8d66|0x92db|
        0x904d|0x904e|0x9050|0x9051|0x9053|0x9054|
        0x9058|0x9059|0x905b|0x905c|0x905e|0x905f|
        0x9063|0x9064|0x9066|0x9067|0x9069|0x906a=>1,
        _=>return None,
    })
}
fn query(
    ctx: *mut c_void,
    program: u32,
    driver: Option<Driver>,
    write: Option<Write>,
) -> Result<Query, u32> {
    let (Some(driver), Some(write)) = (driver, write) else {
        return Err(BAD_MEMORY);
    };
    if ctx.is_null() {
        return Err(BAD_MEMORY);
    }
    Ok(Query {
        ctx,
        driver,
        write,
        program,
    })
}
fn code(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(0)
}

/// # Safety
/// Synchronous callbacks must respect typed output capacity and retain no
/// buffers; context must remain live during this call.
#[no_mangle]
pub unsafe extern "C" fn armr_uniform_query_v1(
    kind: u32,
    program: u32,
    location: i32,
    output: u64,
    ctx: *mut c_void,
    driver: Option<Driver>,
    write: Option<Write>,
) -> u32 {
    code((|| {
        let q = query(ctx, program, driver, write)?;
        let width = q.width(location)?;
        let mut result = [0u32; 16];
        match kind {
            0 => {
                let mut fp = [0f32; 16];
                q.call(3, location as u32, 0, &mut fp, &mut Meta::default())?;
                for (to, v) in result.iter_mut().zip(fp) {
                    *to = v.to_bits();
                }
            }
            1 => {
                let mut iv = [0i32; 16];
                q.call(4, location as u32, 0, &mut iv, &mut Meta::default())?;
                for (to, v) in result.iter_mut().zip(iv) {
                    *to = v as u32;
                }
            }
            2 => q.call(5, location as u32, 0, &mut result, &mut Meta::default())?,
            _ => return Err(INVALID_OPERATION),
        }
        let mut bytes = [0u8; 64];
        for (dst, v) in bytes.chunks_exact_mut(4).zip(result) {
            dst.copy_from_slice(&v.to_le_bytes());
        }
        q.publish(&[(output, &bytes[..width * 4])])
    })())
}

/// # Safety
/// As above; outputs must hold four guest addresses: length, count, type,
/// name. For block name only length and name are used.
#[no_mangle]
pub unsafe extern "C" fn armr_uniform_active_v1(
    kind: u32,
    program: u32,
    index: u32,
    capacity: i32,
    outputs: *const u64,
    ctx: *mut c_void,
    driver: Option<Driver>,
    write: Option<Write>,
) -> u32 {
    code((|| {
        if outputs.is_null() {
            return Err(BAD_MEMORY);
        }
        let o = unsafe { std::slice::from_raw_parts(outputs, 4) };
        let q = query(ctx, program, driver, write)?;
        let kind = match kind {
            0 => Active::Uniform,
            1 => Active::Block,
            2 => Active::Attribute,
            _ => return Err(INVALID_VALUE),
        };
        if capacity < 0 {
            return Err(INVALID_VALUE);
        }
        if capacity > 0 && o[3] == 0 {
            return Err(BAD_MEMORY);
        }
        // The advertised guest capacity is not an allocation request. Limit
        // staging to the driver's actual maximum name length (including NUL)
        // and still issue the native query to validate the program and index.
        let longest =
            usize::try_from(q.program_iv(kind.longest())?).map_err(|_| INVALID_OPERATION)?;
        let staging = (capacity as usize).min(longest).max(1);
        if staging > MAX_NAME {
            return Err(OOM);
        }
        let mut name = allocate::<u8>(staging)?;
        let mut m = q.active(index, &mut name, kind)?;
        if capacity == 0 {
            m.length = 0;
        }
        let len = m.length.to_le_bytes();
        let n = m.count.to_le_bytes();
        let ty = m.ty.to_le_bytes();
        let name_out = if capacity == 0 {
            &[][..]
        } else {
            &name[..m.length as usize + 1]
        };
        q.publish(&[
            (o[3], name_out),
            (o[0], &len),
            (if kind != Active::Block { o[1] } else { 0 }, &n),
            (if kind != Active::Block { o[2] } else { 0 }, &ty),
        ])
    })())
}

/// # Safety
/// Same synchronous driver/guest callback contract as the query function.
#[no_mangle]
pub unsafe extern "C" fn armr_uniform_blockiv_v1(
    program: u32,
    index: u32,
    pname: u32,
    output: u64,
    ctx: *mut c_void,
    driver: Option<Driver>,
    write: Option<Write>,
) -> u32 {
    code((|| {
        let q = query(ctx, program, driver, write)?;
        if output == 0 {
            return Err(BAD_MEMORY);
        }
        let mut count = [0i32; 1];
        if !matches!(pname, 0x8a3f..=0x8a44 | 0x8a46) {
            return Err(INVALID_ENUM);
        }
        let n = if pname == 0x8a43 {
            // GL_UNIFORM_BLOCK_ACTIVE_UNIFORM_INDICES
            q.call(6, index, 0x8a42, &mut count, &mut Meta::default())?;
            if !(0..=MAX_ENTRIES).contains(&count[0]) {
                return Err(INVALID_OPERATION);
            }
            count[0] as usize
        } else {
            1
        };
        let mut values = allocate::<i32>(n.max(1))?;
        q.call(6, index, pname, &mut values, &mut Meta::default())?;
        let mut bytes = allocate::<u8>(n * 4)?;
        for (dst, v) in bytes.chunks_exact_mut(4).zip(values) {
            dst.copy_from_slice(&v.to_le_bytes());
        }
        q.publish(&[(output, &bytes)])
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Rig {
        output: Vec<u8>,
        queries: u32,
        deny: bool,
    }
    unsafe extern "C" fn fake(
        ctx: *mut c_void,
        op: u32,
        _program: u32,
        a: u32,
        _b: u32,
        data: *mut c_void,
        cap: usize,
        meta: *mut Meta,
    ) -> u32 {
        let rig = unsafe { &mut *ctx.cast::<Rig>() };
        rig.queries += 1;
        let m = unsafe { &mut *meta };
        match op {
            0 => unsafe {
                data.cast::<i32>().write(match a {
                    0x8b82 => 1,
                    0x8b86 => 1,
                    0x8b87 => 32,
                    _ => 0,
                })
            },
            1 => {
                let n = b"lights[0].color[0]\0";
                if cap < n.len() {
                    return INVALID_VALUE;
                }
                unsafe { std::ptr::copy_nonoverlapping(n.as_ptr(), data.cast(), n.len()) };
                *m = Meta {
                    length: (n.len() - 1) as i32,
                    count: 3,
                    ty: 0x8b51,
                };
            }
            2 => {
                let n = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), cap) };
                m.count = match n {
                    b"lights[0].color[0]\0" => 3,
                    b"lights[0].color[1]\0" => 20,
                    b"lights[0].color[2]\0" => 79,
                    _ => -1,
                };
            }
            3 => unsafe { std::ptr::copy_nonoverlapping([1f32, 2., 3.].as_ptr(), data.cast(), 3) },
            _ => return INVALID_ENUM,
        }
        0
    }
    unsafe extern "C" fn write(
        ctx: *mut c_void,
        address: u64,
        src: *const c_void,
        len: usize,
    ) -> i32 {
        let r = unsafe { &mut *ctx.cast::<Rig>() };
        if r.deny {
            return 0;
        }
        let Some(dst) = r.output.get_mut(address as usize..address as usize + len) else {
            return 0;
        };
        if !src.is_null() {
            dst.copy_from_slice(unsafe { std::slice::from_raw_parts(src.cast::<u8>(), len) });
        }
        1
    }
    #[test]
    fn structured_noncontiguous_array_query_writes_exact_words() {
        let mut r = Rig {
            output: vec![0x7e; 32],
            ..Rig::default()
        };
        let run = |r: &mut Rig, loc| unsafe {
            armr_uniform_query_v1(
                0,
                1,
                loc,
                4,
                (r as *mut Rig).cast(),
                Some(fake),
                Some(write),
            )
        };
        assert_eq!(run(&mut r, 79), 0);
        let mut expected = vec![0x7e; 32];
        expected[4..16].copy_from_slice(
            &[1f32, 2., 3.]
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect::<Vec<_>>(),
        );
        assert_eq!(r.output, expected);
        assert_eq!(run(&mut r, 99), INVALID_OPERATION);
        assert_eq!(r.output, expected);
        r.deny = true;
        assert_eq!(run(&mut r, 79), BAD_MEMORY);
        assert_eq!(r.output, expected);
    }

    #[test]
    fn core_widths_match_gles_type_tokens() {
        assert_eq!(components(0x8b56), Some(1));
        assert_eq!(components(0x8dc7), Some(3));
        assert_eq!(components(0x8b6a), Some(12));
        assert_eq!(components(0x8b5c), Some(16));
        assert_eq!(components(0x8d66), Some(1));
        assert_eq!(components(0xdead), None);
    }
}
