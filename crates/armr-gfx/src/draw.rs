//! Bounded ES2 shader/program and VBO draw path. Guest strings/arrays are
//! copied; an attrib pointer is a checked VBO byte offset, never a host address.
//! New contexts acquire a fresh object namespace. This is not general GLES2.
use crate::{status, CurrentSurface, CurrentView, GfxError};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::{AtomicU32, Ordering},
};
pub const IMPORTS: &[&str] = &[
    "glCreateShader",
    "glShaderSource",
    "glCompileShader",
    "glGetShaderiv",
    "glCreateProgram",
    "glAttachShader",
    "glBindAttribLocation",
    "glLinkProgram",
    "glGetProgramiv",
    "glUseProgram",
    "glGenBuffers",
    "glBindBuffer",
    "glBufferData",
    "glEnableVertexAttribArray",
    "glDisableVertexAttribArray",
    "glVertexAttribPointer",
    "glDrawArrays",
    "glDeleteBuffers",
    "glDeleteShader",
    "glDeleteProgram",
    "glDetachShader",
    "glGenTextures",
    "glActiveTexture",
    "glBindTexture",
    "glTexParameteri",
    "glPixelStorei",
    "glTexImage2D",
    "glTexSubImage2D",
    "glDeleteTextures",
    "glGetUniformLocation",
    "glUniform1i",
    "glGetAttribLocation",
];
pub(crate) const ENUM: u32 = 0x0500;
pub(crate) const VALUE: u32 = 0x0501;
pub(crate) const OP: u32 = 0x0502;
pub(crate) const OOM: u32 = 0x0505;
pub(crate) const MAX_OBJS: usize = 256;
const BUF: usize = 8 << 20;
const TOTAL: usize = 32 << 20;
const SOURCE: usize = 64 << 10;
const ARRAY: u32 = 0x8892;
const FLOAT: u32 = 0x1406;
pub trait ObjectIo {
    fn read(&self, addr: u64, out: &mut [u8]) -> bool;
    fn writable(&self, addr: u64, len: usize) -> bool;
    fn write(&mut self, addr: u64, bytes: &[u8]) -> bool;
}
#[repr(C)]
pub struct DrawApi {
    pub version: u32,
    pub size: u32,
    pub execute: unsafe extern "C" fn(
        *const CurrentView,
        u32,
        *const u32,
        *const u8,
        usize,
        *mut u32,
        *mut u32,
    ) -> i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawError {
    Guest(u32),
    Memory,
    Unsupported,
    Backend(GfxError),
}
pub(crate) type R<T> = Result<T, DrawError>;
#[derive(Default)]
struct Shader {
    name: u32,
    deleted: bool,
}
#[derive(Default)]
struct Program {
    name: u32,
    deleted: bool,
    shaders: BTreeSet<u32>,
}
struct Buffer {
    name: u32,
    len: usize,
}
#[derive(Default, Clone, Copy)]
struct Attrib {
    enabled: bool,
    buffer: u32,
    offset: usize,
    w: usize,
    stride: usize,
}
#[derive(Default)]
pub(crate) struct Objects {
    tex: crate::texture::Textures,
    sh: BTreeMap<u32, Shader>,
    pg: BTreeMap<u32, Program>,
    bf: BTreeMap<u32, Buffer>,
    array: u32,
    program: u32,
    attr: [Attrib; 8],
}
pub(crate) fn id() -> R<u32> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| DrawError::Guest(OOM))
}
fn argi(x: u64) -> i32 {
    x as u32 as i32
}
pub(crate) fn nonneg(x: u64) -> R<usize> {
    usize::try_from(argi(x)).map_err(|_| DrawError::Guest(VALUE))
}
fn out(io: &mut impl ObjectIo, a: u64, v: u32) -> R<()> {
    if !io.write(a, &v.to_le_bytes()) {
        Err(DrawError::Memory)
    } else {
        Ok(())
    }
}
fn slot(ptr: u64, index: usize, width: usize) -> R<u64> {
    if ptr == 0 {
        return Err(DrawError::Memory);
    }
    ptr.checked_add((index * width) as u64)
        .ok_or(DrawError::Memory)
}
pub(crate) fn get<const N: usize>(io: &impl ObjectIo, base: u64, i: usize) -> R<[u8; N]> {
    let mut bytes = [0; N];
    if io.read(slot(base, i, N)?, &mut bytes) {
        Ok(bytes)
    } else {
        Err(DrawError::Memory)
    }
}
fn cstring(io: &impl ObjectIo, p: u64, budget: usize) -> R<Vec<u8>> {
    let mut v = Vec::new();
    for i in 0..=budget {
        let b = get::<1>(io, p, i)?[0];
        if b == 0 {
            return Ok(v);
        }
        if i < budget {
            v.push(b);
        }
    }
    Err(DrawError::Guest(VALUE))
}
fn sources(io: &impl ObjectIo, n: usize, p: u64, lengths: u64) -> R<Vec<u8>> {
    if n > 32 {
        return Err(DrawError::Guest(VALUE));
    }
    let mut s = Vec::new();
    for i in 0..n {
        let addr = u64::from_le_bytes(get(io, p, i)?);
        let len = if lengths == 0 {
            -1
        } else {
            i32::from_le_bytes(get(io, lengths, i)?)
        };
        if len < 0 {
            s.extend(cstring(io, addr, SOURCE - s.len())?);
        } else {
            let n = len as usize;
            if n > SOURCE - s.len() {
                return Err(DrawError::Guest(VALUE));
            }
            let end = s.len();
            s.resize(end + n, 0);
            if n != 0 && (addr == 0 || !io.read(addr, &mut s[end..])) {
                return Err(DrawError::Memory);
            }
        }
    }
    Ok(s)
}
impl Objects {
    fn shader(&self, id: u32) -> R<u32> {
        self.sh
            .get(&id)
            .map(|x| x.name)
            .ok_or(DrawError::Guest(VALUE))
    }
    fn program(&self, id: u32) -> R<u32> {
        self.pg
            .get(&id)
            .map(|x| x.name)
            .ok_or(DrawError::Guest(VALUE))
    }
    fn room(&self, n: usize) -> R<()> {
        if self.tex.count() + self.bf.len() + self.sh.len() + self.pg.len() + n > MAX_OBJS {
            Err(DrawError::Guest(OOM))
        } else {
            Ok(())
        }
    }
    fn sweep(&mut self) {
        let current = self.program;
        self.pg.retain(|&k, p| !p.deleted || k == current);
        self.sh
            .retain(|k, s| !s.deleted || self.pg.values().any(|p| p.shaders.contains(k)));
    }
    pub(crate) fn call(
        &mut self,
        api: &DrawApi,
        surface: &CurrentSurface<'_>,
        name: &str,
        x: [u64; 9],
        io: &mut impl ObjectIo,
    ) -> R<u32> {
        if api.version != 1 || api.size as usize != std::mem::size_of::<DrawApi>() {
            return Err(DrawError::Backend(GfxError::Abi));
        }
        let opcode = IMPORTS
            .iter()
            .position(|s| *s == name)
            .ok_or(DrawError::Unsupported)? as u32
            + 1;
        let invoke = |op: u32, args: [u32; 6], data: &[u8]| -> R<u32> {
            let (mut val, mut err) = (0, 0);
            // SAFETY: validated native table from the context owner. Each borrowed
            // Rust slice and out-pointer lives for the synchronous call. No guest address crosses.
            status(unsafe {
                (api.execute)(
                    &surface.view,
                    op,
                    args.as_ptr(),
                    data.as_ptr(),
                    data.len(),
                    &mut val,
                    &mut err,
                )
            })
            .map_err(DrawError::Backend)?;
            if err != 0 {
                Err(DrawError::Guest(err))
            } else {
                Ok(val)
            }
        };
        let mut a = [0; 6];
        a.copy_from_slice(&x.map(|k| k as u32)[..6]);
        if (22..=29).contains(&opcode) {
            if opcode == 22 {
                self.room(nonneg(x[0])?)?;
            }
            return self.tex.call(opcode, x, io, invoke);
        }
        match name {
            "glCreateShader" | "glCreateProgram" => {
                self.room(1)?;
                let i = id()?;
                let v = invoke(opcode, a, &[])?;
                if v == 0 {
                    return Ok(0);
                }
                if opcode == 1 {
                    self.sh.insert(
                        i,
                        Shader {
                            name: v,
                            deleted: false,
                        },
                    );
                } else {
                    self.pg.insert(
                        i,
                        Program {
                            name: v,
                            ..Default::default()
                        },
                    );
                }
                Ok(i)
            }
            "glShaderSource" => {
                let h = self.shader(a[0])?;
                let data = sources(io, nonneg(x[1])?, x[2], x[3])?;
                invoke(opcode, [h, 0, 0, 0, 0, 0], &data)
            }
            "glCompileShader" => invoke(opcode, [self.shader(a[0])?, 0, 0, 0, 0, 0], &[]),
            "glGetShaderiv" | "glGetProgramiv" => {
                let h = if opcode == 4 {
                    self.shader(a[0])?
                } else {
                    self.program(a[0])?
                };
                if x[2] == 0 || !io.writable(x[2], 4) {
                    return Err(DrawError::Memory);
                }
                // Whitelist ES2 single-integer queries. No multi-value driver query may be routed into one GLint.
                if !(if opcode == 4 {
                    matches!(a[1], 0x8b4f | 0x8b80 | 0x8b81 | 0x8b84 | 0x8b88)
                } else {
                    matches!(a[1], 0x8b80 | 0x8b82..=0x8b87 | 0x8b89 | 0x8b8a)
                }) {
                    return Err(DrawError::Guest(ENUM));
                }
                let v = invoke(opcode, [h, a[1], 0, 0, 0, 0], &[])?;
                out(io, x[2], v)?;
                Ok(0)
            }
            "glAttachShader" | "glDetachShader" => {
                let p = self.program(a[0])?;
                let s = self.shader(a[1])?;
                invoke(opcode, [p, s, 0, 0, 0, 0], &[])?;
                let set = &mut self.pg.get_mut(&a[0]).unwrap().shaders;
                if opcode == 6 {
                    set.insert(a[1]);
                } else {
                    set.remove(&a[1]);
                    self.sweep();
                }
                Ok(0)
            }
            "glBindAttribLocation" => {
                let p = self.program(a[0])?;
                if a[1] >= 8 {
                    return Err(DrawError::Guest(VALUE));
                }
                let mut data = cstring(io, x[2], 256)?;
                data.push(0);
                invoke(opcode, [p, a[1], 0, 0, 0, 0], &data)
            }
            "glLinkProgram" => invoke(opcode, [self.program(a[0])?, 0, 0, 0, 0, 0], &[]),
            "glUseProgram" => {
                let h = if a[0] == 0 { 0 } else { self.program(a[0])? };
                invoke(opcode, [h, 0, 0, 0, 0, 0], &[])?;
                self.program = a[0];
                self.sweep();
                Ok(0)
            }
            "glGenBuffers" => {
                let n = nonneg(x[0])?;
                self.room(n)?;
                if n == 0 {
                    return Ok(0);
                }
                if x[1] == 0 || !io.writable(x[1], n * 4) {
                    return Err(DrawError::Memory);
                }
                let mut pending = Vec::new();
                let allocate = (|| {
                    for _ in 0..n {
                        let i = id()?;
                        let h = invoke(opcode, [0; 6], &[])?;
                        if h == 0 {
                            return Err(DrawError::Guest(OOM));
                        }
                        pending.push((i, h));
                    }
                    Ok(())
                })();
                if let Err(e) = allocate {
                    for (_, h) in pending {
                        invoke(18, [h, 0, 0, 0, 0, 0], &[])?;
                    }
                    return Err(e);
                }
                let result: Vec<u8> = pending.iter().flat_map(|(i, _)| i.to_le_bytes()).collect();
                if !io.write(x[1], &result) {
                    for (_, h) in pending {
                        invoke(18, [h, 0, 0, 0, 0, 0], &[])?;
                    }
                    return Err(DrawError::Memory);
                }
                for (i, h) in pending {
                    self.bf.insert(i, Buffer { name: h, len: 0 });
                }
                Ok(0)
            }
            "glBindBuffer" => {
                if a[0] != ARRAY {
                    return Err(DrawError::Guest(ENUM));
                }
                let h = if a[1] == 0 {
                    0
                } else {
                    self.bf.get(&a[1]).ok_or(DrawError::Guest(OP))?.name
                };
                invoke(opcode, [h, 0, 0, 0, 0, 0], &[])?;
                self.array = a[1];
                Ok(0)
            }
            "glBufferData" => {
                if a[0] != ARRAY {
                    return Err(DrawError::Guest(ENUM));
                }
                let old = self.bf.get(&self.array).ok_or(DrawError::Guest(OP))?.len;
                let n = usize::try_from(x[1] as i64).map_err(|_| DrawError::Guest(VALUE))?;
                if n > BUF || self.bf.values().map(|b| b.len).sum::<usize>() - old + n > TOTAL {
                    return Err(DrawError::Guest(OOM));
                }
                let mut data = vec![0; n];
                if x[2] != 0 && n > 0 && !io.read(x[2], &mut data) {
                    return Err(DrawError::Memory);
                }
                invoke(opcode, [a[3], 0, 0, 0, 0, 0], &data)?;
                self.bf.get_mut(&self.array).unwrap().len = n;
                Ok(0)
            }
            "glEnableVertexAttribArray" | "glDisableVertexAttribArray" => {
                let att = self
                    .attr
                    .get_mut(a[0] as usize)
                    .ok_or(DrawError::Guest(VALUE))?;
                invoke(opcode, a, &[])?;
                att.enabled = opcode == 14;
                Ok(0)
            }
            "glVertexAttribPointer" => {
                let att = self
                    .attr
                    .get_mut(a[0] as usize)
                    .ok_or(DrawError::Guest(VALUE))?;
                if !self.bf.contains_key(&self.array) {
                    return Err(DrawError::Guest(OP));
                }
                if a[2] != FLOAT {
                    return Err(DrawError::Guest(ENUM));
                }
                if !(1..=4).contains(&a[1]) || !(0..=255).contains(&argi(x[4])) || x[5] > BUF as u64
                {
                    return Err(DrawError::Guest(VALUE));
                }
                if a[4] % 4 != 0 || x[5] % 4 != 0 {
                    return Err(DrawError::Guest(OP));
                }
                invoke(opcode, a, &[])?;
                att.buffer = self.array;
                att.offset = x[5] as usize;
                att.w = a[1] as usize * 4;
                att.stride = if a[4] == 0 { att.w } else { a[4] as usize };
                Ok(0)
            }
            "glDrawArrays" => {
                let first = nonneg(x[1])?;
                let n = nonneg(x[2])?;
                if n > 1 << 20 {
                    return Err(DrawError::Guest(VALUE));
                }
                if self.program == 0 {
                    return Err(DrawError::Guest(OP));
                }
                if n != 0 {
                    for att in self.attr.iter().filter(|a| a.enabled) {
                        let len = self.bf.get(&att.buffer).ok_or(DrawError::Guest(OP))?.len;
                        let end = (first + n - 1)
                            .checked_mul(att.stride)
                            .and_then(|v| v.checked_add(att.offset))
                            .and_then(|v| v.checked_add(att.w));
                        if end.is_none_or(|e| e > len) {
                            return Err(DrawError::Guest(OP));
                        }
                    }
                }
                invoke(opcode, a, &[])
            }
            "glDeleteBuffers" => {
                let n = nonneg(x[0])?;
                if n > MAX_OBJS {
                    return Err(DrawError::Guest(VALUE));
                }
                let ids = (0..n)
                    .map(|i| get(io, x[1], i).map(u32::from_le_bytes))
                    .collect::<R<Vec<_>>>()?;
                for i in ids {
                    if let Some(b) = self.bf.get(&i) {
                        invoke(opcode, [b.name, 0, 0, 0, 0, 0], &[])?;
                        self.bf.remove(&i);
                        if self.array == i {
                            self.array = 0
                        }
                        for att in &mut self.attr {
                            if att.buffer == i {
                                att.buffer = 0
                            }
                        }
                    }
                }
                Ok(0)
            }
            "glDeleteShader" | "glDeleteProgram" => {
                if a[0] == 0 {
                    return Ok(0);
                }
                let h = if opcode == 19 {
                    self.shader(a[0])?
                } else {
                    self.program(a[0])?
                };
                invoke(opcode, [h, 0, 0, 0, 0, 0], &[])?;
                if opcode == 19 {
                    self.sh.get_mut(&a[0]).unwrap().deleted = true;
                } else {
                    self.pg.get_mut(&a[0]).unwrap().deleted = true;
                }
                self.sweep();
                Ok(0)
            }
            "glGetUniformLocation" | "glGetAttribLocation" => {
                let p = self.program(a[0])?;
                let mut text = cstring(io, x[1], 256)?;
                text.push(0);
                invoke(opcode, [p, 0, 0, 0, 0, 0], &text)
            }
            "glUniform1i" => invoke(opcode, a, &[]),
            _ => Err(DrawError::Unsupported),
        }
    }
}
