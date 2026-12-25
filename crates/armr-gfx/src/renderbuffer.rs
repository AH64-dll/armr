//! Ported depth/stencil renderbuffers. Storage charged conservatively at four
//! bytes per pixel, including deleted objects retained by a non-current FBO.
use crate::draw::{id, nonneg, DrawError, ObjectIo, ENUM, MAX_OBJS, OOM, OP, R, VALUE};
use std::collections::BTreeMap;
#[derive(Default)]
struct Renderbuffer {
    name: u32,
    bytes: usize,
    refs: usize,
    deleted: bool,
}
#[derive(Default)]
pub(crate) struct Renderbuffers {
    map: BTreeMap<u32, Renderbuffer>,
    bound: u32,
    charged: usize,
}
impl Renderbuffers {
    pub(crate) fn bound(&self) -> u32 {
        self.bound
    }
    pub(crate) fn count(&self) -> usize {
        self.map.len()
    }
    pub(crate) fn name(&self, id: u32) -> R<u32> {
        self.map
            .get(&id)
            .filter(|b| !b.deleted)
            .map(|b| b.name)
            .ok_or(DrawError::Guest(OP))
    }
    pub(crate) fn retain(&mut self, id: u32) {
        if let Some(b) = self.map.get_mut(&id) {
            b.refs += 1;
        }
    }
    fn sweep(&mut self, id: u32) {
        if self.map.get(&id).is_some_and(|b| b.refs == 0 && b.deleted) {
            let b = self.map.remove(&id).unwrap();
            self.charged -= b.bytes;
        }
    }
    pub(crate) fn release(&mut self, id: u32) {
        if let Some(b) = self.map.get_mut(&id) {
            b.refs -= 1;
        }
        self.sweep(id);
    }
    pub(crate) fn retire(&mut self, id: u32) {
        if let Some(b) = self.map.get_mut(&id) {
            b.deleted = true;
        }
        if self.bound == id {
            self.bound = 0;
        }
        self.sweep(id);
    }
    pub(crate) fn call(
        &mut self,
        op: u32,
        x: [u64; 9],
        io: &mut impl ObjectIo,
        call: impl Fn(u32, [u32; 6], &[u8]) -> R<u32>,
    ) -> R<u32> {
        let a = x.map(|k| k as u32);
        match op {
            59 => {
                let n = nonneg(x[0])?;
                if n == 0 {
                    return Ok(0);
                }
                if n > MAX_OBJS - self.map.len() {
                    return Err(DrawError::Guest(OOM));
                }
                if x[1] == 0 || !io.writable(x[1], n * 4) {
                    return Err(DrawError::Memory);
                }
                let mut names = Vec::with_capacity(n);
                let alloc = (|| {
                    for _ in 0..n {
                        let g = id()?;
                        let h = call(op, [0; 6], &[])?;
                        if h == 0 {
                            return Err(DrawError::Guest(OOM));
                        }
                        names.push((g, h));
                    }
                    let bytes = names
                        .iter()
                        .flat_map(|(g, _)| g.to_le_bytes())
                        .collect::<Vec<_>>();
                    if io.write(x[1], &bytes) {
                        Ok(())
                    } else {
                        Err(DrawError::Memory)
                    }
                })();
                if let Err(e) = alloc {
                    for (_, h) in names {
                        call(63, [h, 0, 0, 0, 0, 0], &[])?;
                    }
                    return Err(e);
                }
                for (g, h) in names {
                    self.map.insert(
                        g,
                        Renderbuffer {
                            name: h,
                            ..Default::default()
                        },
                    );
                }
                Ok(0)
            }
            60 | 61 | 65 if a[0] != 0x8d41 => Err(DrawError::Guest(ENUM)),
            60 => {
                let h = if a[1] == 0 { 0 } else { self.name(a[1])? };
                call(op, [h, 0, 0, 0, 0, 0], &[])?;
                self.bound = a[1];
                Ok(0)
            }
            61 => {
                if !matches!(a[1], 0x81a5 | 0x8d48 | 0x88f0) {
                    return Err(DrawError::Guest(ENUM));
                }
                let (w, h) = (nonneg(x[2])?, nonneg(x[3])?);
                if w > 2048 || h > 2048 {
                    return Err(DrawError::Guest(VALUE));
                }
                let b = self.map.get_mut(&self.bound).ok_or(DrawError::Guest(OP))?;
                let bytes = w * h * 4;
                let total = self.charged - b.bytes + bytes;
                if total > 32 << 20 {
                    return Err(DrawError::Guest(OOM));
                }
                call(op, [a[1], w as u32, h as u32, 0, 0, 0], &[])?;
                self.charged = total;
                b.bytes = bytes;
                Ok(0)
            }
            64 => {
                if let Ok(h) = self.name(a[0]) {
                    call(op, [h, 0, 0, 0, 0, 0], &[])
                } else {
                    Ok(0)
                }
            }
            65 => {
                if !matches!(a[1],0x8d42..=0x8d44|0x8d50..=0x8d55) {
                    return Err(DrawError::Guest(ENUM));
                }
                if self.bound == 0 {
                    return Err(DrawError::Guest(OP));
                }
                if x[2] == 0 || !io.writable(x[2], 4) {
                    return Err(DrawError::Memory);
                }
                let n = call(op, [a[1], 0, 0, 0, 0, 0], &[])?;
                if io.write(x[2], &n.to_le_bytes()) {
                    Ok(0)
                } else {
                    Err(DrawError::Memory)
                }
            }
            _ => Err(DrawError::Unsupported),
        }
    }
}
