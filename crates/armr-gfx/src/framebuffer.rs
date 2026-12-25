//! ES2 RGBA level-zero colour attachments. Native names never escape. A deleted
//! texture may still occupy storage through an attachment to a non-current FBO.
use crate::draw::{get, id, nonneg, DrawError, ObjectIo, ENUM, MAX_OBJS, OOM, OP, R, VALUE};
use crate::texture::Textures;
use std::collections::BTreeMap;
const TARGET: u32 = 0x8d40;
#[derive(Default)]
struct Fbo {
    name: u32,
    attachment: u32,
    ds: [u32; 2],
}
#[derive(Default)]
pub(crate) struct Framebuffers {
    map: BTreeMap<u32, Fbo>,
    bound: u32,
    rb: crate::renderbuffer::Renderbuffers,
}
impl Framebuffers {
    pub(crate) fn bound(&self) -> u32 {
        self.bound
    }
    pub(crate) fn color_attachment(&self) -> u32 {
        self.map.get(&self.bound).map_or(0, |f| f.attachment)
    }
    pub(crate) fn renderbuffer_binding(&self) -> u32 {
        self.rb.bound()
    }
    pub(crate) fn count(&self) -> usize {
        self.map.len() + self.rb.count()
    }
    pub(crate) fn target(&self, t: &Textures) -> (u32, u32, u32) {
        if let Some(f) = self.map.get(&self.bound) {
            let (w, h) = t.size(f.attachment);
            (f.name, w, h)
        } else {
            (0, 0, 0)
        }
    }
    pub(crate) fn delete_textures(
        &mut self,
        t: &mut Textures,
        x: [u64; 9],
        io: &mut impl ObjectIo,
        call: impl Fn(u32, [u32; 6], &[u8]) -> R<u32>,
    ) -> R<u32> {
        let n = nonneg(x[0])?;
        if n > MAX_OBJS {
            return Err(DrawError::Guest(VALUE));
        }
        let names = (0..n)
            .map(|i| get(io, x[1], i).map(u32::from_le_bytes))
            .collect::<R<Vec<_>>>()?;
        for id in names {
            if let Ok(h) = t.name(id) {
                call(29, [h, 0, 0, 0, 0, 0], &[])?;
                if let Some(f) = self.map.get_mut(&self.bound) {
                    if f.attachment == id {
                        f.attachment = 0;
                        t.release(id);
                    }
                }
                t.retire(id);
            }
        }
        Ok(0)
    }
    pub(crate) fn call(
        &mut self,
        t: &mut Textures,
        op: u32,
        x: [u64; 9],
        io: &mut impl ObjectIo,
        call: impl Fn(u32, [u32; 6], &[u8]) -> R<u32>,
    ) -> R<u32> {
        let a = x.map(|v| v as u32);
        match op {
            53 => {
                let n = nonneg(x[0])?;
                if n > MAX_OBJS - self.map.len() {
                    return Err(DrawError::Guest(OOM));
                }
                if n == 0 {
                    return Ok(0);
                }
                if x[1] == 0 || !io.writable(x[1], n * 4) {
                    return Err(DrawError::Memory);
                }
                let mut pending = Vec::with_capacity(n);
                let result = (|| {
                    for _ in 0..n {
                        let g = id()?;
                        let h = call(53, [0; 6], &[])?;
                        if h == 0 {
                            return Err(DrawError::Guest(OOM));
                        }
                        pending.push((g, h));
                    }
                    let b = pending
                        .iter()
                        .flat_map(|(g, _)| g.to_le_bytes())
                        .collect::<Vec<_>>();
                    if io.write(x[1], &b) {
                        Ok(())
                    } else {
                        Err(DrawError::Memory)
                    }
                })();
                if let Err(e) = result {
                    for (_, h) in pending {
                        call(57, [h, 0, 0, 0, 0, 0], &[])?;
                    }
                    return Err(e);
                }
                for (g, h) in pending {
                    self.map.insert(
                        g,
                        Fbo {
                            name: h,
                            ..Default::default()
                        },
                    );
                }
                Ok(0)
            }
            54..=56 if a[0] != TARGET => Err(DrawError::Guest(ENUM)),
            54 => {
                let h = if a[1] == 0 {
                    0
                } else {
                    self.map.get(&a[1]).ok_or(DrawError::Guest(OP))?.name
                };
                call(op, [h, 0, 0, 0, 0, 0], &[])?;
                self.bound = a[1];
                Ok(0)
            }
            55 => {
                if a[1] != 0x8ce0 || a[2] != 0x0de1 {
                    return Err(DrawError::Guest(ENUM));
                }
                if a[4] != 0 {
                    return Err(DrawError::Guest(VALUE));
                }
                let f = self.map.get_mut(&self.bound).ok_or(DrawError::Guest(OP))?;
                let h = if a[3] == 0 { 0 } else { t.name(a[3])? };
                call(op, [h, 0, 0, 0, 0, 0], &[])?;
                if f.attachment != a[3] {
                    t.retain(a[3]);
                    t.release(f.attachment);
                    f.attachment = a[3];
                }
                Ok(0)
            }
            56 => call(op, [0; 6], &[]),
            57 => {
                let n = nonneg(x[0])?;
                if n > MAX_OBJS {
                    return Err(DrawError::Guest(VALUE));
                }
                let names = (0..n)
                    .map(|i| get(io, x[1], i).map(u32::from_le_bytes))
                    .collect::<R<Vec<_>>>()?;
                for id in names {
                    if let Some(f) = self.map.get(&id) {
                        call(op, [f.name, 0, 0, 0, 0, 0], &[])?;
                        t.release(f.attachment);
                        for h in f.ds {
                            self.rb.release(h);
                        }
                        self.map.remove(&id);
                        if self.bound == id {
                            self.bound = 0;
                        }
                    }
                }
                Ok(0)
            }
            58 => {
                if let Some(f) = self.map.get(&a[0]) {
                    call(op, [f.name, 0, 0, 0, 0, 0], &[])
                } else {
                    Ok(0)
                }
            }
            62 => {
                if a[0] != TARGET || a[2] != 0x8d41 {
                    return Err(DrawError::Guest(ENUM));
                }
                let range = match a[1] {
                    0x8d00 => 0..1,
                    0x8d20 => 1..2,
                    0x821a => 0..2,
                    _ => return Err(DrawError::Guest(ENUM)),
                };
                let h = if a[3] == 0 { 0 } else { self.rb.name(a[3])? };
                let f = self.map.get_mut(&self.bound).ok_or(DrawError::Guest(OP))?;
                call(op, [a[1], h, 0, 0, 0, 0], &[])?;
                for slot in &mut f.ds[range] {
                    if *slot != a[3] {
                        self.rb.retain(a[3]);
                        self.rb.release(*slot);
                        *slot = a[3];
                    }
                }
                Ok(0)
            }
            63 => {
                let n = nonneg(x[0])?;
                if n > MAX_OBJS {
                    return Err(DrawError::Guest(VALUE));
                }
                let ids = (0..n)
                    .map(|i| get(io, x[1], i).map(u32::from_le_bytes))
                    .collect::<R<Vec<_>>>()?;
                for id in ids {
                    if let Ok(h) = self.rb.name(id) {
                        call(op, [h, 0, 0, 0, 0, 0], &[])?;
                        if let Some(f) = self.map.get_mut(&self.bound) {
                            for slot in &mut f.ds {
                                if *slot == id {
                                    *slot = 0;
                                    self.rb.release(id);
                                }
                            }
                        }
                        self.rb.retire(id);
                    }
                }
                Ok(0)
            }
            66 => {
                if a[0] != TARGET
                    || !matches!(a[1], 0x8ce0 | 0x8d00 | 0x8d20)
                    || !matches!(a[2], 0x8cd0..=0x8cd3)
                {
                    return Err(DrawError::Guest(ENUM));
                }
                let f = self.map.get(&self.bound).ok_or(DrawError::Guest(OP))?;
                if x[3] == 0 || !io.writable(x[3], 4) {
                    return Err(DrawError::Memory);
                }
                let actual = call(op, [a[1], a[2], 0, 0, 0, 0], &[])?;
                let val = if a[2] == 0x8cd1 {
                    match a[1] {
                        0x8ce0 => f.attachment,
                        0x8d00 => f.ds[0],
                        _ => f.ds[1],
                    }
                } else {
                    actual
                };
                if !io.write(x[3], &val.to_le_bytes()) {
                    return Err(DrawError::Memory);
                }
                Ok(0)
            }
            59..=65 => self.rb.call(op, x, io, call),
            _ => Err(DrawError::Unsupported),
        }
    }
}
