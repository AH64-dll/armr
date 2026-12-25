//! Bounded ES2 shader/program and VBO draw path. Guest strings/arrays are
//! copied; an attrib pointer is a checked VBO byte offset, never a host address.
//! New contexts acquire a fresh object namespace. This is not general GLES2.
use crate::{status, CurrentSurface, CurrentView, GfxError, Surface};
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
    "glBufferSubData",
    "glDrawElements",
    "glUniform1fv",
    "glUniform2fv",
    "glUniform3fv",
    "glUniform4fv",
    "glUniform1iv",
    "glUniform2iv",
    "glUniform3iv",
    "glUniform4iv",
    "glUniformMatrix2fv",
    "glUniformMatrix3fv",
    "glUniformMatrix4fv",
    "glUniform2i",
    "glUniform3i",
    "glUniform4i",
    "glUniform1f",
    "glUniform2f",
    "glUniform3f",
    "glUniform4f",
    "glGenFramebuffers",
    "glBindFramebuffer",
    "glFramebufferTexture2D",
    "glCheckFramebufferStatus",
    "glDeleteFramebuffers",
    "glIsFramebuffer",
    "glGenRenderbuffers",
    "glBindRenderbuffer",
    "glRenderbufferStorage",
    "glFramebufferRenderbuffer",
    "glDeleteRenderbuffers",
    "glIsRenderbuffer",
    "glGetRenderbufferParameteriv",
    "glGetFramebufferAttachmentParameteriv",
    "glGenerateMipmap",
    "glIsTexture",
    "glTexParameterf",
    "glTexParameterfv",
    "glTexParameteriv",
    "glGetTexParameterfv",
    "glGetTexParameteriv",
    "glIsBuffer",
    "glIsShader",
    "glIsProgram",
    "glIsEnabled",
    "glValidateProgram",
    "glReleaseShaderCompiler",
    "glGetBufferParameteriv",
    "glVertexAttrib1f",
    "glVertexAttrib2f",
    "glVertexAttrib3f",
    "glVertexAttrib4f",
    "glVertexAttrib1fv",
    "glVertexAttrib2fv",
    "glVertexAttrib3fv",
    "glVertexAttrib4fv",
    "glGetVertexAttribPointerv",
    "glCopyTexImage2D",
    "glCopyTexSubImage2D",
    "glCompressedTexImage2D",
    "glCompressedTexSubImage2D",
    "glGenVertexArrays",
    "glBindVertexArray",
    "glDeleteVertexArrays",
    "glIsVertexArray",
    "glGenVertexArraysOES",
    "glBindVertexArrayOES",
    "glDeleteVertexArraysOES",
    "glIsVertexArrayOES",
    "glGenVertexArraysEXT",
    "glBindVertexArrayEXT",
    "glDeleteVertexArraysEXT",
    "glIsVertexArrayEXT",
    "glVertexAttribDivisor",
    "glDrawArraysInstanced",
    "glDrawElementsInstanced",
    "glVertexAttribDivisorANGLE",
    "glDrawArraysInstancedANGLE",
    "glDrawElementsInstancedANGLE",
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
const ELEMENT: u32 = 0x8893;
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
    deleted: bool,
    data: Vec<u8>,
    index_cache: Option<IndexWindow>,
}
#[derive(Clone, Copy)]
struct IndexWindow {
    at: usize,
    count: usize,
    width: usize,
    max: Option<usize>,
}
impl Buffer {
    fn max_index(&mut self, at: usize, count: usize, width: usize) -> R<Option<usize>> {
        if let Some(w) = self.index_cache {
            if (at, count, width) == (w.at, w.count, w.width) {
                return Ok(w.max);
            }
        }
        let end = count
            .checked_mul(width)
            .and_then(|n| at.checked_add(n))
            .ok_or(DrawError::Guest(OP))?;
        let src = self.data.get(at..end).ok_or(DrawError::Guest(OP))?;
        let max = match width {
            1 => src.iter().copied().max().map(usize::from),
            2 => src
                .chunks_exact(2)
                .map(|w| usize::from(u16::from_le_bytes([w[0], w[1]])))
                .max(),
            _ => return Err(DrawError::Guest(ENUM)),
        };
        self.index_cache = Some(IndexWindow {
            at,
            count,
            width,
            max,
        });
        Ok(max)
    }
}
#[derive(Default, Clone, Copy)]
struct Attrib {
    enabled: bool,
    buffer: u32,
    offset: usize,
    w: usize,
    stride: usize,
    divisor: u32,
}
#[derive(Default, Clone, Copy)]
struct VertexState {
    elements: u32,
    attr: [Attrib; 8],
}
impl VertexState {
    fn refers(&self, id: u32) -> bool {
        self.elements == id || self.attr.iter().any(|a| a.buffer == id)
    }
}
#[derive(Default)]
struct Vao {
    name: u32,
    state: VertexState,
}
#[derive(Default)]
pub(crate) struct Objects {
    tex: crate::texture::Textures,
    fb: crate::framebuffer::Framebuffers,
    sh: BTreeMap<u32, Shader>,
    pg: BTreeMap<u32, Program>,
    bf: BTreeMap<u32, Buffer>,
    array: u32,
    elements: u32,
    program: u32,
    attr: [Attrib; 8],
    current_vao: u32,
    default_vao: VertexState,
    vaos: BTreeMap<u32, Vao>,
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
    pub(crate) fn shader(&self, id: u32) -> R<u32> {
        self.sh
            .get(&id)
            .map(|x| x.name)
            .ok_or(DrawError::Guest(VALUE))
    }
    pub(crate) fn program(&self, id: u32) -> R<u32> {
        self.pg
            .get(&id)
            .map(|x| x.name)
            .ok_or(DrawError::Guest(VALUE))
    }
    pub(crate) fn query_binding(&self, key: u32) -> Option<u32> {
        match key {
            0x8b8d => Some(self.program),
            0x8894 => Some(self.array),
            0x8895 => Some(self.elements),
            0x85b5 => Some(self.current_vao),
            0x8ca7 => Some(self.fb.renderbuffer_binding()),
            0x8ca6 => Some(self.fb.bound()),
            0x8069 => Some(self.tex.binding()),
            _ => None,
        }
    }
    pub(crate) fn virtual_shader(&self, native: u32) -> R<u32> {
        self.sh
            .iter()
            .find_map(|(id, s)| (s.name == native).then_some(*id))
            .ok_or(DrawError::Backend(GfxError::Abi))
    }
    pub(crate) fn vertex_binding(&self, index: usize) -> R<u32> {
        Ok(self.attr.get(index).ok_or(DrawError::Guest(VALUE))?.buffer)
    }
    pub(crate) fn target(&self) -> (u32, u32, u32) {
        self.fb.target(&self.tex)
    }
    fn room(&self, n: usize) -> R<()> {
        if self.fb.count()
            + self.tex.count()
            + self.bf.len()
            + self.sh.len()
            + self.pg.len()
            + self.vaos.len()
            + n
            > MAX_OBJS
        {
            Err(DrawError::Guest(OOM))
        } else {
            Ok(())
        }
    }
    fn state(&self) -> VertexState {
        VertexState {
            elements: self.elements,
            attr: self.attr,
        }
    }
    fn restore_vao(&mut self, next: u32) {
        let old = self.state();
        if self.current_vao == 0 {
            self.default_vao = old;
        } else if let Some(v) = self.vaos.get_mut(&self.current_vao) {
            v.state = old;
        }
        let state = if next == 0 {
            self.default_vao
        } else {
            self.vaos[&next].state
        };
        self.elements = state.elements;
        self.attr = state.attr;
        self.current_vao = next;
    }
    fn sweep_buffers(&mut self) {
        let active = self.state();
        let vao = self.current_vao;
        let array = self.array;
        let default = self.default_vao;
        let vaos = &self.vaos;
        self.bf.retain(|id, b| {
            !b.deleted
                || array == *id
                || active.refers(*id)
                || (vao != 0 && default.refers(*id))
                || vaos
                    .iter()
                    .any(|(v, state)| *v != vao && state.state.refers(*id))
        });
    }
    fn vao_call(
        &mut self,
        opcode: u32,
        x: [u64; 9],
        io: &mut impl ObjectIo,
        call: impl Fn(u32, [u32; 6], &[u8]) -> R<u32>,
    ) -> R<u32> {
        // All admitted spellings are identical native operations in the same
        // owned context. The driver independently refuses unavailable VAOs.
        let op = 94 + (opcode - 94) % 4;
        let a = x.map(|v| v as u32);
        match op {
            94 => {
                let n = nonneg(x[0])?;
                self.room(n)?;
                if n == 0 {
                    return Ok(0);
                }
                if x[1] == 0 || !io.writable(x[1], n * 4) {
                    return Err(DrawError::Memory);
                }
                let mut pending = Vec::new();
                let result = (|| {
                    for _ in 0..n {
                        let id = id()?;
                        let h = call(94, [0; 6], &[])?;
                        if h == 0 {
                            return Err(DrawError::Guest(OOM));
                        }
                        pending.push((id, h));
                    }
                    let bytes = pending
                        .iter()
                        .flat_map(|(i, _)| i.to_le_bytes())
                        .collect::<Vec<_>>();
                    if io.write(x[1], &bytes) {
                        Ok(())
                    } else {
                        Err(DrawError::Memory)
                    }
                })();
                if let Err(e) = result {
                    for (_, h) in pending {
                        call(96, [h, 0, 0, 0, 0, 0], &[])?;
                    }
                    return Err(e);
                }
                for (id, name) in pending {
                    self.vaos.insert(
                        id,
                        Vao {
                            name,
                            ..Default::default()
                        },
                    );
                }
                Ok(0)
            }
            95 => {
                let native = if a[0] == 0 {
                    0
                } else {
                    self.vaos.get(&a[0]).ok_or(DrawError::Guest(OP))?.name
                };
                call(op, [native, 0, 0, 0, 0, 0], &[])?;
                self.restore_vao(a[0]);
                self.sweep_buffers();
                Ok(0)
            }
            96 => {
                let n = nonneg(x[0])?;
                if n > MAX_OBJS {
                    return Err(DrawError::Guest(VALUE));
                }
                let ids = (0..n)
                    .map(|i| get(io, x[1], i).map(u32::from_le_bytes))
                    .collect::<R<Vec<_>>>()?;
                for id in ids {
                    if let Some(v) = self.vaos.get(&id) {
                        call(op, [v.name, 0, 0, 0, 0, 0], &[])?;
                        if self.current_vao == id {
                            self.restore_vao(0);
                        }
                        self.vaos.remove(&id);
                        self.sweep_buffers();
                    }
                }
                Ok(0)
            }
            97 => {
                if let Some(v) = self.vaos.get(&a[0]) {
                    call(op, [v.name, 0, 0, 0, 0, 0], &[])
                } else {
                    Ok(0)
                }
            }
            _ => Err(DrawError::Unsupported),
        }
    }
    fn sweep(&mut self) {
        let current = self.program;
        self.pg.retain(|&k, p| !p.deleted || k == current);
        self.sh
            .retain(|k, s| !s.deleted || self.pg.values().any(|p| p.shaders.contains(k)));
    }
    fn bound(&self, target: u32) -> R<u32> {
        match target {
            ARRAY => Ok(self.array),
            ELEMENT => Ok(self.elements),
            _ => Err(DrawError::Guest(ENUM)),
        }
    }
    fn check_vertex(&self, last: usize, instances: usize) -> R<()> {
        for att in self.attr.iter().filter(|a| a.enabled) {
            let limit = self
                .bf
                .get(&att.buffer)
                .ok_or(DrawError::Guest(OP))?
                .data
                .len();
            let fetch = if att.divisor == 0 {
                last
            } else {
                (instances - 1) / att.divisor as usize
            };
            let end = fetch
                .checked_mul(att.stride)
                .and_then(|k| k.checked_add(att.offset))
                .and_then(|k| k.checked_add(att.w));
            if end.is_none_or(|end| end > limit) {
                return Err(DrawError::Guest(OP));
            }
        }
        Ok(())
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
            if opcode == 29 {
                return self.fb.delete_textures(&mut self.tex, x, io, invoke);
            }
            return self.tex.call(opcode, x, io, invoke);
        }
        if (106..=111).contains(&opcode) {
            let op = 106 + (opcode - 106) % 3;
            if op == 106 {
                let att = self
                    .attr
                    .get_mut(a[0] as usize)
                    .ok_or(DrawError::Guest(VALUE))?;
                invoke(op, a, &[])?;
                att.divisor = a[1];
                return Ok(0);
            }
            if self.program == 0 {
                return Err(DrawError::Guest(OP));
            }
            if op == 107 {
                let first = nonneg(x[1])?;
                let n = nonneg(x[2])?;
                let instances = nonneg(x[3])?;
                if n > 1 << 20
                    || instances > 4096
                    || n.checked_mul(instances).is_none_or(|v| v > 1 << 20)
                {
                    return Err(DrawError::Guest(VALUE));
                }
                if n != 0 && instances != 0 {
                    self.check_vertex(first + n - 1, instances)?;
                }
                return invoke(op, [a[0], a[1], a[2], a[3], 0, 0], &[]);
            }
            let n = nonneg(x[1])?;
            let instances = nonneg(x[4])?;
            if n > 1 << 20
                || instances > 4096
                || n.checked_mul(instances).is_none_or(|v| v > 1 << 20)
            {
                return Err(DrawError::Guest(VALUE));
            }
            let ix = match a[2] {
                0x1401 => 1,
                0x1403 => 2,
                _ => return Err(DrawError::Guest(ENUM)),
            };
            let at = usize::try_from(x[3]).map_err(|_| DrawError::Guest(OP))?;
            if at % ix != 0 {
                return Err(DrawError::Guest(OP));
            }
            let buf = self
                .bf
                .get_mut(&self.elements)
                .ok_or(DrawError::Guest(OP))?;
            let max = buf.max_index(at, n, ix)?;
            if instances != 0 {
                if let Some(max) = max {
                    self.check_vertex(max, instances)?;
                }
            }
            return invoke(op, [a[0], a[1], a[2], at as u32, a[4], 0], &[]);
        }
        if (94..=105).contains(&opcode) {
            return self.vao_call(opcode, x, io, invoke);
        }
        if matches!(opcode, 90 | 91) {
            let (fb, w, h) = self.target();
            let extent = if fb == 0 {
                surface.extent().map_err(DrawError::Backend)?
            } else {
                crate::Extent {
                    width: w,
                    height: h,
                }
            };
            if fb != 0 {
                let attached = self.fb.color_attachment();
                if attached == 0 {
                    return Err(DrawError::Guest(0x0506));
                }
                if attached == self.tex.binding() {
                    return Err(DrawError::Guest(OP));
                }
            }
            return self.tex.copy(opcode, x, extent, invoke);
        }
        if (92..=93).contains(&opcode) {
            return self.tex.call(opcode, x, io, invoke);
        }
        if (67..=73).contains(&opcode) {
            return self.tex.call(opcode, x, io, invoke);
        }
        if (53..=66).contains(&opcode) {
            if matches!(opcode, 53 | 59) {
                self.room(nonneg(x[0])?)?;
            }
            return self.fb.call(&mut self.tex, opcode, x, io, invoke);
        }
        match name {
            "glIsBuffer" | "glIsShader" | "glIsProgram" => {
                let native = match opcode {
                    74 => self.bf.get(&a[0]).filter(|b| !b.deleted).map(|b| b.name),
                    75 => self.sh.get(&a[0]).map(|s| s.name),
                    _ => self.pg.get(&a[0]).map(|p| p.name),
                };
                if let Some(h) = native {
                    invoke(opcode, [h, 0, 0, 0, 0, 0], &[])
                } else {
                    Ok(0)
                }
            }
            "glIsEnabled" | "glReleaseShaderCompiler" => invoke(opcode, a, &[]),
            "glValidateProgram" => invoke(opcode, [self.program(a[0])?, 0, 0, 0, 0, 0], &[]),
            "glGetBufferParameteriv" => {
                let id = self.bound(a[0])?;
                if id == 0 {
                    return Err(DrawError::Guest(OP));
                }
                if !matches!(a[1], 0x8764 | 0x8765) {
                    return Err(DrawError::Guest(ENUM));
                }
                if x[2] == 0 || !io.writable(x[2], 4) {
                    return Err(DrawError::Memory);
                }
                let value = invoke(opcode, a, &[])?;
                out(io, x[2], value)?;
                Ok(0)
            }
            _ if (81..=88).contains(&opcode) => {
                if a[0] >= 8 {
                    return Err(DrawError::Guest(VALUE));
                }
                if opcode >= 85 {
                    let n = (opcode - 84) as usize;
                    let mut args = [0; 6];
                    args[0] = a[0];
                    for i in 0..n {
                        args[i + 1] = u32::from_le_bytes(get(io, x[1], i)?);
                    }
                    invoke(opcode, args, &[])
                } else {
                    invoke(opcode, a, &[])
                }
            }
            "glGetVertexAttribPointerv" => {
                let att = self
                    .attr
                    .get(a[0] as usize)
                    .ok_or(DrawError::Guest(VALUE))?;
                if a[1] != 0x8645 {
                    return Err(DrawError::Guest(ENUM));
                }
                // Only an offset in an owned buffer was ever installed; never expose driver pointers.
                if x[2] == 0
                    || !io.writable(x[2], 8)
                    || !io.write(x[2], &(att.offset as u64).to_le_bytes())
                {
                    return Err(DrawError::Memory);
                }
                Ok(0)
            }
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
                    self.bf.insert(
                        i,
                        Buffer {
                            name: h,
                            deleted: false,
                            data: Vec::new(),
                            index_cache: None,
                        },
                    );
                }
                Ok(0)
            }
            "glBindBuffer" => {
                self.bound(a[0])?;
                let h = if a[1] == 0 {
                    0
                } else {
                    self.bf
                        .get(&a[1])
                        .filter(|b| !b.deleted)
                        .ok_or(DrawError::Guest(OP))?
                        .name
                };
                // Keep the original v1 ARRAY calls compatible with previously built adapters.
                let native_op = if a[0] == ARRAY { opcode } else { 0x1000 };
                invoke(native_op, [h, 0, 0, 0, 0, 0], &[])?;
                if a[0] == ARRAY {
                    self.array = a[1]
                } else {
                    self.elements = a[1]
                }
                self.sweep_buffers();
                Ok(0)
            }
            "glBufferData" => {
                let id = self.bound(a[0])?;
                let old = self.bf.get(&id).ok_or(DrawError::Guest(OP))?.data.len();
                let n = usize::try_from(x[1] as i64).map_err(|_| DrawError::Guest(VALUE))?;
                if n > BUF
                    || self.bf.values().map(|b| b.data.len()).sum::<usize>() - old + n > TOTAL
                {
                    return Err(DrawError::Guest(OOM));
                }
                let mut data = vec![0; n];
                if x[2] != 0 && n > 0 && !io.read(x[2], &mut data) {
                    return Err(DrawError::Memory);
                }
                let native_op = if a[0] == ARRAY { opcode } else { 0x1001 };
                invoke(native_op, [a[3], 0, 0, 0, 0, 0], &data)?;
                // Keep one bounded authoritative CPU mirror even if an ARRAY
                // buffer is later rebound as ELEMENT_ARRAY_BUFFER.
                let b = self.bf.get_mut(&id).unwrap();
                b.data = data;
                b.index_cache = None;
                Ok(0)
            }
            "glBufferSubData" => {
                let id = self.bound(a[0])?;
                let buf = self.bf.get_mut(&id).ok_or(DrawError::Guest(OP))?;
                let offset = usize::try_from(x[1] as i64).map_err(|_| DrawError::Guest(VALUE))?;
                let n = usize::try_from(x[2] as i64).map_err(|_| DrawError::Guest(VALUE))?;
                if offset.checked_add(n).is_none_or(|end| end > buf.data.len()) {
                    return Err(DrawError::Guest(VALUE));
                }
                let mut data = vec![0; n];
                if n > 0 && (x[3] == 0 || !io.read(x[3], &mut data)) {
                    return Err(DrawError::Memory);
                }
                invoke(opcode, [a[0], offset as u32, 0, 0, 0, 0], &data)?;
                buf.data[offset..offset + n].copy_from_slice(&data);
                buf.index_cache = None;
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
                let element_width = match a[2] {
                    0x1400 | 0x1401 => 1u32,
                    0x1402 | 0x1403 => 2,
                    FLOAT | 0x140c => 4,
                    _ => return Err(DrawError::Guest(ENUM)),
                };
                if !(1..=4).contains(&a[1]) || !(0..=255).contains(&argi(x[4])) || x[5] > BUF as u64
                {
                    return Err(DrawError::Guest(VALUE));
                }
                if a[4] % element_width != 0 || x[5] % u64::from(element_width) != 0 {
                    return Err(DrawError::Guest(OP));
                }
                invoke(opcode, a, &[])?;
                att.buffer = self.array;
                att.offset = x[5] as usize;
                att.w = (a[1] * element_width) as usize;
                att.stride = if a[4] == 0 { att.w } else { a[4] as usize };
                self.sweep_buffers();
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
                if n > 0 {
                    self.check_vertex(first + n - 1, 1)?;
                }
                invoke(opcode, a, &[])
            }
            "glDrawElements" => {
                if self.program == 0 {
                    return Err(DrawError::Guest(OP));
                }
                let buf = self
                    .bf
                    .get_mut(&self.elements)
                    .ok_or(DrawError::Guest(OP))?;
                let n = nonneg(x[1])?;
                if n > 1 << 20 {
                    return Err(DrawError::Guest(VALUE));
                }
                let ix = match a[2] {
                    0x1401 => 1,
                    0x1403 => 2,
                    _ => return Err(DrawError::Guest(ENUM)),
                };
                let at = usize::try_from(x[3]).map_err(|_| DrawError::Guest(OP))?;
                if at % ix != 0 {
                    return Err(DrawError::Guest(OP));
                }
                let max = buf.max_index(at, n, ix)?;
                if let Some(last) = max {
                    self.check_vertex(last, 1)?;
                }
                invoke(opcode, [a[0], a[1], a[2], at as u32, 0, 0], &[])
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
                    if let Some(b) = self.bf.get(&i).filter(|b| !b.deleted) {
                        invoke(opcode, [b.name, 0, 0, 0, 0, 0], &[])?;
                        self.bf.get_mut(&i).unwrap().deleted = true;
                        if self.elements == i {
                            self.elements = 0;
                        }
                        if self.array == i {
                            self.array = 0
                        }
                        for att in &mut self.attr {
                            if att.buffer == i {
                                att.buffer = 0
                            }
                        }
                        self.sweep_buffers();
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
            "glUniform1i" | "glUniform2i" | "glUniform3i" | "glUniform4i" | "glUniform1f"
            | "glUniform2f" | "glUniform3f" | "glUniform4f" => invoke(opcode, a, &[]),
            _ if (35..=45).contains(&opcode) => {
                let count = nonneg(x[1])?;
                let (width, ptr) = match opcode {
                    35..=38 => (opcode - 34, x[2]),
                    39..=42 => (opcode - 38, x[2]),
                    43..=45 => {
                        if a[2] as u8 != 0 {
                            return Err(DrawError::Guest(VALUE));
                        }
                        ((opcode - 41).pow(2), x[3])
                    }
                    _ => unreachable!(),
                };
                let bytes = count
                    .checked_mul(width as usize * 4)
                    .filter(|n| *n <= 16 * 1024)
                    .ok_or(DrawError::Guest(VALUE))?;
                // Discard valid (-1) uniform locations without touching guest data;
                // a zero-count native call still obtains the current driver's error.
                if a[0] == u32::MAX {
                    return invoke(opcode, [a[0], 0, 0, 0, 0, 0], &[]);
                }
                let mut data = vec![0; bytes];
                if bytes != 0 && (ptr == 0 || !io.read(ptr, &mut data)) {
                    return Err(DrawError::Memory);
                }
                invoke(opcode, [a[0], a[1], 0, 0, 0, 0], &data)
            }
            _ => Err(DrawError::Unsupported),
        }
    }
}

#[cfg(test)]
mod vao_lifetimes {
    use super::*;
    #[test]
    fn retired_buffer_charge_survives_inactive_and_active_array_refs() {
        let mut o = Objects::default();
        o.bf.insert(
            41,
            Buffer {
                name: 1,
                deleted: true,
                data: vec![0; 128],
                index_cache: None,
            },
        );
        let mut v = Vao {
            name: 2,
            ..Default::default()
        };
        v.state.elements = 41;
        v.state.attr[0].buffer = 41;
        o.vaos.insert(17, v);
        o.sweep_buffers();
        assert_eq!(o.bf[&41].data.len(), 128);
        o.restore_vao(17);
        o.sweep_buffers();
        assert!(o.bf.contains_key(&41));
        o.elements = 0;
        o.attr[0].buffer = 0;
        o.sweep_buffers();
        assert!(!o.bf.contains_key(&41));
    }
}

#[cfg(test)]
mod instance_bounds {
    use super::*;
    #[test]
    fn independent_vertex_and_instance_fetch_ranges() {
        let mut o = Objects::default();
        o.bf.insert(
            1,
            Buffer {
                name: 1,
                deleted: false,
                data: vec![0; 32],
                index_cache: None,
            },
        );
        o.bf.insert(
            2,
            Buffer {
                name: 2,
                deleted: false,
                data: vec![0; 8],
                index_cache: None,
            },
        );
        o.attr[0] = Attrib {
            enabled: true,
            buffer: 1,
            offset: 0,
            w: 8,
            stride: 8,
            divisor: 0,
        };
        o.attr[1] = Attrib {
            enabled: true,
            buffer: 2,
            offset: 0,
            w: 4,
            stride: 4,
            divisor: 2,
        };
        assert_eq!(o.check_vertex(3, 4), Ok(()));
        assert_eq!(o.check_vertex(3, 5), Err(DrawError::Guest(OP)));
        assert_eq!(o.check_vertex(4, 4), Err(DrawError::Guest(OP)));
        assert_eq!(o.check_vertex(3, 1), Ok(()));
    }
}
