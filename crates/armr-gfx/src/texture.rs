//! ES2 2D texture levels and generated mips. Native GL sees owned, checked bytes.
//! Non-2D targets, sized ES3 storage and PBOs are excluded; only actual ETC1 compression is admitted.
use crate::draw::{get, id, nonneg, DrawError, ObjectIo, ENUM, MAX_OBJS, OOM, OP, R, VALUE};
use std::collections::BTreeMap;
const TARGET: u32 = 0x0de1;
const UBYTE: u32 = 0x1401;
pub(crate) const ETC1: u32 = 0x8d64;
const LEVELS: usize = 12;
const BUDGET: usize = 32 << 20;
#[derive(Default, Clone, Copy)]
struct Level {
    w: u32,
    h: u32,
    format: u32,
}
impl Level {
    fn bytes(self) -> usize {
        let uncompressed = self.w as usize * self.h as usize * 4;
        if self.format == ETC1 {
            uncompressed.max(self.w.div_ceil(4) as usize * self.h.div_ceil(4) as usize * 8)
        } else {
            uncompressed
        }
    }
}
fn pixel_size(format: u32, ty: u32) -> R<usize> {
    match (format, ty) {
        (0x1906 | 0x1909, UBYTE) => Ok(1),
        (0x190a, UBYTE) | (0x1907, 0x8363) | (0x1908, 0x8033 | 0x8034) => Ok(2),
        (0x1907, UBYTE) => Ok(3),
        (0x1908, UBYTE) => Ok(4),
        _ => Err(DrawError::Guest(ENUM)),
    }
}
const UNIT: u32 = 0x84c0;
#[derive(Default)]
struct Texture {
    name: u32,
    retired: bool,
    references: usize,
    levels: [Level; LEVELS],
}
#[derive(Default)]
pub(crate) struct Textures {
    map: BTreeMap<u32, Texture>,
    units: [u32; 8],
    active: usize,
    unpack: u32,
}
impl Textures {
    fn charge(&self) -> usize {
        self.map
            .values()
            .flat_map(|t| t.levels.iter())
            .map(|l| l.bytes())
            .sum()
    }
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
            .map(|t| (t.levels[0].w, t.levels[0].h))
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
    pub(crate) fn copy(
        &mut self,
        op: u32,
        x: [u64; 9],
        source: crate::Extent,
        invoke: impl Fn(u32, [u32; 6], &[u8]) -> R<u32>,
    ) -> R<u32> {
        let a = x.map(|v| v as u32);
        if a[0] != TARGET {
            return Err(DrawError::Guest(ENUM));
        }
        let level = nonneg(x[1])?;
        if level >= LEVELS {
            return Err(DrawError::Guest(VALUE));
        }
        let id = self.binding();
        let old = self.map.get(&id).ok_or(DrawError::Guest(OP))?.levels[level];
        let (sx, sy, w, h, dx, dy) = if op == 90 {
            if !matches!(a[2], 0x1906..=0x190a) {
                return Err(DrawError::Guest(ENUM));
            }
            if a[7] != 0 {
                return Err(DrawError::Guest(VALUE));
            }
            (
                nonneg(x[3])?,
                nonneg(x[4])?,
                nonneg(x[5])?,
                nonneg(x[6])?,
                0,
                0,
            )
        } else {
            (
                nonneg(x[4])?,
                nonneg(x[5])?,
                nonneg(x[6])?,
                nonneg(x[7])?,
                nonneg(x[2])?,
                nonneg(x[3])?,
            )
        };
        if w > (2048 >> level)
            || h > (2048 >> level)
            || sx + w > source.width as usize
            || sy + h > source.height as usize
        {
            return Err(DrawError::Guest(VALUE));
        }
        if op == 90 {
            let next = Level {
                w: w as u32,
                h: h as u32,
                format: a[2],
            };
            if self.charge() - old.bytes() + next.bytes() > BUDGET {
                return Err(DrawError::Guest(OOM));
            }
            invoke(
                op,
                [level as u32, a[2], sx as u32, sy as u32, w as u32, h as u32],
                &[],
            )?;
            self.map.get_mut(&id).unwrap().levels[level] = next;
        } else {
            if old.format == 0 || old.format == ETC1 {
                return Err(DrawError::Guest(OP));
            }
            if dx + w > old.w as usize || dy + h > old.h as usize {
                return Err(DrawError::Guest(VALUE));
            }
            invoke(
                op,
                [
                    level as u32,
                    dx as u32,
                    dy as u32,
                    sx as u32,
                    sy as u32,
                    w as u32,
                ],
                &(h as u32).to_le_bytes(),
            )?;
        }
        Ok(0)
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
                if a[0] != TARGET {
                    return Err(DrawError::Guest(ENUM));
                }
                let level = nonneg(x[1])?;
                if level >= LEVELS {
                    return Err(DrawError::Guest(VALUE));
                }
                let format = a[6];
                let ty = a[7];
                let bpp = pixel_size(format, ty)?;
                let id = self.units[self.active];
                let old = self.map.get(&id).ok_or(DrawError::Guest(OP))?.levels[level];
                let (l, b, w, h) = if op == 27 {
                    if a[2] != format || a[5] != 0 {
                        return Err(DrawError::Guest(VALUE));
                    }
                    (0, 0, nonneg(x[3])?, nonneg(x[4])?)
                } else {
                    (nonneg(x[2])?, nonneg(x[3])?, nonneg(x[4])?, nonneg(x[5])?)
                };
                let max = 2048 >> level;
                if w > max || h > max {
                    return Err(DrawError::Guest(VALUE));
                }
                let next = Level {
                    w: w as u32,
                    h: h as u32,
                    format,
                };
                if op == 28 {
                    if old.format != format {
                        return Err(DrawError::Guest(OP));
                    }
                    if l + w > old.w as usize || b + h > old.h as usize {
                        return Err(DrawError::Guest(VALUE));
                    }
                } else if self.charge() - old.bytes() + next.bytes() > BUDGET {
                    return Err(DrawError::Guest(OOM));
                }
                let align = if self.unpack == 0 {
                    4
                } else {
                    self.unpack as usize
                };
                let row = w * bpp;
                let stride = row.next_multiple_of(align);
                let n = if h == 0 { 0 } else { (h - 1) * stride + row };
                let mut bytes = vec![0; n];
                if n > 0 {
                    if x[8] == 0 {
                        if op == 28 {
                            return Err(DrawError::Memory);
                        }
                    } else if !io.read(x[8], &mut bytes) {
                        return Err(DrawError::Memory);
                    }
                }
                invoke(
                    if op == 27 { 0x1004 } else { 0x1005 },
                    [
                        l as u32,
                        b as u32,
                        w as u32,
                        h as u32,
                        align as u32 | ((level as u32) << 8),
                        format | (ty << 16),
                    ],
                    &bytes,
                )?;
                if op == 27 {
                    self.map.get_mut(&id).unwrap().levels[level] = next;
                }
                Ok(0)
            }
            92 => {
                if a[0] != TARGET || a[2] != ETC1 {
                    return Err(DrawError::Guest(ENUM));
                }
                let level = nonneg(x[1])?;
                let (w, h) = (nonneg(x[3])?, nonneg(x[4])?);
                if level >= LEVELS || w > (2048 >> level) || h > (2048 >> level) || a[5] != 0 {
                    return Err(DrawError::Guest(VALUE));
                }
                let n = w.div_ceil(4) * h.div_ceil(4) * 8;
                if nonneg(x[6])? != n {
                    return Err(DrawError::Guest(VALUE));
                }
                let id = self.binding();
                let old = self.map.get(&id).ok_or(DrawError::Guest(OP))?.levels[level];
                let next = Level {
                    w: w as u32,
                    h: h as u32,
                    format: ETC1,
                };
                if self.charge() - old.bytes() + next.bytes() > BUDGET {
                    return Err(DrawError::Guest(OOM));
                }
                let mut bytes = vec![0; n];
                if n != 0 && (x[7] == 0 || !io.read(x[7], &mut bytes)) {
                    return Err(DrawError::Memory);
                }
                invoke(op, [level as u32, w as u32, h as u32, ETC1, 0, 0], &bytes)?;
                self.map.get_mut(&id).unwrap().levels[level] = next;
                Ok(0)
            }
            93 => {
                // The base OES ETC1 extension does not permit compressed
                // subimage updates. Do not advertise the separate sub-texture extension.
                if a[0] != TARGET || a[6] != ETC1 {
                    return Err(DrawError::Guest(ENUM));
                }
                Err(DrawError::Guest(OP))
            }
            67 => {
                if a[0] != TARGET {
                    return Err(DrawError::Guest(ENUM));
                }
                let id = self.units[self.active];
                let t = self.map.get(&id).ok_or(DrawError::Guest(OP))?;
                let base = t.levels[0];
                if base.format == 0 || base.w == 0 || base.h == 0 {
                    return Err(DrawError::Guest(OP));
                }
                let mut levels = t.levels;
                let mut l = base;
                let mut i = 1;
                while l.w > 1 || l.h > 1 {
                    l.w = (l.w / 2).max(1);
                    l.h = (l.h / 2).max(1);
                    levels[i] = l;
                    i += 1;
                }
                let charged = self.charge() - t.levels.iter().map(|l| l.bytes()).sum::<usize>()
                    + levels.iter().map(|l| l.bytes()).sum::<usize>();
                if charged > BUDGET {
                    return Err(DrawError::Guest(OOM));
                }
                invoke(op, [0; 6], &[])?;
                self.map.get_mut(&id).unwrap().levels = levels;
                Ok(0)
            }
            68 => {
                if let Ok(h) = self.name(a[0]) {
                    invoke(op, [h, 0, 0, 0, 0, 0], &[])
                } else {
                    Ok(0)
                }
            }
            69..=73 => {
                if a[0] != TARGET || !matches!(a[1], 0x2800..=0x2803) {
                    return Err(DrawError::Guest(ENUM));
                }
                if self.units[self.active] == 0 {
                    return Err(DrawError::Guest(OP));
                }
                if op >= 72 {
                    if x[2] == 0 || !io.writable(x[2], 4) {
                        return Err(DrawError::Memory);
                    }
                    let value = invoke(op, args, &[])?;
                    if !io.write(x[2], &value.to_le_bytes()) {
                        return Err(DrawError::Memory);
                    }
                    Ok(0)
                } else {
                    if op == 70 || op == 71 {
                        args[2] = u32::from_le_bytes(get(io, x[2], 0)?);
                    }
                    invoke(op, args, &[])
                }
            }
            _ => Err(DrawError::Unsupported),
        }
    }
}
