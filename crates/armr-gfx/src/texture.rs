//! Level-zero RGBA8 texture uploads. Native GL sees owned, bounds-checked bytes.
//! Mip levels, non-2D targets, compressed textures and PBOs are not implemented.
use crate::draw::{id, nonneg, DrawError, ObjectIo, ENUM, MAX_OBJS, OOM, OP, R, VALUE};
use std::collections::BTreeMap;
const TARGET: u32 = 0x0de1;
const RGBA: u32 = 0x1908;
const UBYTE: u32 = 0x1401;
const UNIT: u32 = 0x84c0;
#[derive(Default)]
struct Texture {
    name: u32,
    retired: bool,
    references: usize,
    w: usize,
    h: usize,
}
#[derive(Default)]
pub(crate) struct Textures {
    map: BTreeMap<u32, Texture>,
    units: [u32; 8],
    active: usize,
    unpack: u32,
}
impl Textures {
    pub(crate) fn name(&self, id: u32) -> R<u32> {
        self.map
            .get(&id)
            .filter(|t| !t.retired)
            .map(|t| t.name)
            .ok_or(DrawError::Guest(OP))
    }
    pub(crate) fn size(&self, id: u32) -> (u32, u32) {
        self.map
            .get(&id)
            .map(|t| (t.w as u32, t.h as u32))
            .unwrap_or_default()
    }
    pub(crate) fn retain(&mut self, id: u32) {
        if let Some(t) = self.map.get_mut(&id) {
            t.references += 1;
        }
    }
    pub(crate) fn release(&mut self, id: u32) {
        if let Some(t) = self.map.get_mut(&id) {
            t.references -= 1;
            if t.references == 0 && t.retired {
                self.map.remove(&id);
            }
        }
    }
    pub(crate) fn retire(&mut self, id: u32) {
        if let Some(t) = self.map.get_mut(&id) {
            t.retired = true;
            if t.references == 0 {
                self.map.remove(&id);
            }
        }
        for u in &mut self.units {
            if *u == id {
                *u = 0;
            }
        }
    }
    pub(crate) fn binding(&self) -> u32 {
        self.units[self.active]
    }
    pub(crate) fn count(&self) -> usize {
        self.map.len()
    }
    pub(crate) fn call(
        &mut self,
        op: u32,
        x: [u64; 9],
        io: &mut impl ObjectIo,
        invoke: impl Fn(u32, [u32; 6], &[u8]) -> R<u32>,
    ) -> R<u32> {
        let a = x.map(|k| k as u32);
        let mut args = [0; 6];
        args.copy_from_slice(&a[..6]);
        match op {
            22 => {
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
                let mut allocated = Vec::with_capacity(n);
                let result = (|| {
                    for _ in 0..n {
                        let i = id()?;
                        let name = invoke(op, [0; 6], &[])?;
                        if name == 0 {
                            return Err(DrawError::Guest(OOM));
                        }
                        allocated.push((i, name));
                    }
                    let bytes: Vec<u8> = allocated
                        .iter()
                        .flat_map(|(i, _)| i.to_le_bytes())
                        .collect();
                    if !io.write(x[1], &bytes) {
                        return Err(DrawError::Memory);
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    for (_, name) in allocated {
                        invoke(29, [name, 0, 0, 0, 0, 0], &[])?;
                    }
                    return Err(e);
                }
                for (i, name) in allocated {
                    self.map.insert(
                        i,
                        Texture {
                            name,
                            ..Default::default()
                        },
                    );
                }
                Ok(0)
            }
            23 => {
                if !(UNIT..UNIT + 8).contains(&a[0]) {
                    return Err(DrawError::Guest(ENUM));
                }
                invoke(op, args, &[])?;
                self.active = (a[0] - UNIT) as usize;
                Ok(0)
            }
            24 => {
                if a[0] != TARGET {
                    return Err(DrawError::Guest(ENUM));
                }
                let h = if a[1] == 0 { 0 } else { self.name(a[1])? };
                invoke(op, [h, 0, 0, 0, 0, 0], &[])?;
                self.units[self.active] = a[1];
                Ok(0)
            }
            25 => {
                if a[0] != TARGET || !matches!(a[1], 0x2800..=0x2803) {
                    return Err(DrawError::Guest(ENUM));
                }
                if self.units[self.active] == 0 {
                    return Err(DrawError::Guest(OP));
                }
                invoke(op, args, &[])
            }
            26 => {
                if !matches!(a[0], 0x0cf5 | 0x0d05) {
                    return Err(DrawError::Guest(ENUM));
                }
                if !matches!(a[1], 1 | 2 | 4 | 8) {
                    return Err(DrawError::Guest(VALUE));
                }
                if a[0] == 0x0d05 {
                    invoke(0x1002, args, &[])?;
                } else {
                    invoke(op, args, &[])?;
                    self.unpack = a[1];
                }
                Ok(0)
            }
            27 | 28 => {
                if a[0] != TARGET || a[6] != RGBA || a[7] != UBYTE {
                    return Err(DrawError::Guest(ENUM));
                }
                if a[1] != 0 {
                    return Err(DrawError::Guest(VALUE));
                }
                let tex = self
                    .map
                    .get(&self.units[self.active])
                    .ok_or(DrawError::Guest(OP))?;
                let (l, b, w, h) = if op == 27 {
                    if a[2] != RGBA || a[5] != 0 {
                        return Err(DrawError::Guest(VALUE));
                    }
                    (0, 0, nonneg(x[3])?, nonneg(x[4])?)
                } else {
                    (nonneg(x[2])?, nonneg(x[3])?, nonneg(x[4])?, nonneg(x[5])?)
                };
                if w > 2048 || h > 2048 {
                    return Err(DrawError::Guest(VALUE));
                }
                if op == 28 && (l + w > tex.w || b + h > tex.h) {
                    return Err(DrawError::Guest(VALUE));
                }
                if op == 27
                    && self.map.values().map(|t| t.w * t.h * 4).sum::<usize>() - tex.w * tex.h * 4
                        + w * h * 4
                        > 32 << 20
                {
                    return Err(DrawError::Guest(OOM));
                }
                let align = if self.unpack == 0 {
                    4
                } else {
                    self.unpack as usize
                };
                let row = w * 4;
                let stride = row.next_multiple_of(align);
                let size = if h == 0 { 0 } else { (h - 1) * stride + row };
                let mut bytes = vec![0; size];
                if size > 0 {
                    if x[8] != 0 {
                        if !io.read(x[8], &mut bytes) {
                            return Err(DrawError::Memory);
                        }
                    } else if op == 28 {
                        return Err(DrawError::Memory);
                    }
                }
                invoke(
                    op,
                    [l as u32, b as u32, w as u32, h as u32, align as u32, 0],
                    &bytes,
                )?;
                if op == 27 {
                    let t = self.map.get_mut(&self.units[self.active]).unwrap();
                    t.w = w;
                    t.h = h;
                }
                Ok(0)
            }
            _ => Err(DrawError::Unsupported),
        }
    }
}
